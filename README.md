# Snakebird solver

Finds solutions, and proves the shortest ones, for the levels of **Snakebird**
(Steam, 2015) and **Snakebird Primer** (Steam, 2019). It is a faithful port of the games'
grid rules plus search, with no rendering. Both games have the same rules, so one solver
takes both ([docs/015](docs/015-2026-12-24-snakebird-primer.md)). It is built along the lines of the Fish Fillets solver in
`c:\git\ffwg\solver`.

**You need your own copy of the games**, or of the one you are interested in. The levels
belong to the games and are not in this repository. Buy and install
[Snakebird](https://store.steampowered.com/app/357300/Snakebird/) or
[Snakebird Primer](https://store.steampowered.com/app/1014140/Snakebird_Primer/) on Steam,
then extract them with the script below. This is an unofficial fan project, not affiliated
with Noumenon Games, the authors of Snakebird.

## Getting the levels

Needs the installed game and Python 3 with UnityPy:

```
pip install --no-deps UnityPy
pip install lz4 brotli Pillow attrs fsspec tpk_ar pyfmodex texture2ddecoder
python -I tools/extract_levels.py snakebird
python -I tools/extract_levels.py primer
```

The script only reads the game's files. It writes `levels/<game>/`, which git ignores;
please do not publish it. It looks in Steam's default folder,
`C:\Program Files (x86)\Steam\steamapps\common`. If your game is elsewhere, pass the path
of its data folder (`Snakebird_Data` or `SnakebirdPrimer_Data`) with `--data`.

## Layout

The code is shared. Levels, solutions and results are in a folder per game; `<game>` is
`snakebird` or `primer`.

```
tools/extract_levels.py   levels and level map from the game's Unity scenes -> levels/<game>/ (docs/001, docs/005)
tools/unity_data.py       what it shares: where the games are, how to read their data (docs/015)
tools/decode_save.py      the game's undo history in main.sav -> JSON (test oracle, docs/001 §5)
tools/render_level_map.py    level map + results -> docs/<game>/level-map.svg/.md
tools/import_breadbox.py     Raiter's archive -> solutions/snakebird/breadbox/ (docs/008)
levels/<game>/            extracted levels (not in git, see above; index.json = levels in game order, map.json = level map)
rust/                     crate `sbsolve`: physics, search, CLI, tests (docs/002, docs/003)
rust/src/compact/         BFS for big levels, 5 to 10 times less memory (docs/013)
rust/src/corpus.rs        the two games and their folders
tests-data/<game>/saves/  recorded game states for the oracle test (not in git, docs/002)
tests-data/<game>/bfs-baseline.csv  pinned BFS node counts (tests/bfs_baseline.rs)
solutions/<game>/<No>_<Level>.txt  shortest solution known, says whether proven (format: solutions/README.md, docs/014)
solutions/snakebird/breadbox/  reference: Brian Raiter's shortest-solution archive (tools/import_breadbox.py, docs/008)
docs/                     milestone log of both games
docs/<game>/              results.csv = the results record, results.md + results.xlsx = its views; level map
```

## Use

```
cd rust
cargo build --release
target\release\sbsolve info                          # levels and their contents
target\release\sbsolve show Start_01                 # print the start
target\release\sbsolve solve Start_01                # shortest solution, recorded
target\release\sbsolve solve WIP_TrapHat --seconds 600 --memory max
target\release\sbsolve solve primer/11              # level 11 of Primer
target\release\sbsolve solve --all --game primer     # every level of one game
target\release\sbsolve solve --all --method greedy   # quick, not shortest
target\release\sbsolve solve --levels-list Double07,Triple01 --no-record
target\release\sbsolve verify all                    # replay every saved solution
target\release\sbsolve play Start_01 LLLLLURU        # step through moves
cargo test --release                                 # rules, game oracle, corpus, limits
```

A level is named by its scene (`Two_Birds_01`) or by what the game calls it (`11`, `star1`,
`final`). If both games have such a level, say which: `primer/11`, `snakebird/Tutorial`.
Without `--game`, `--all` means every game whose levels are extracted.

`solve` works like `ffsolve solve` in the Fish Fillets solver: a level (or `--all`,
`--levels-list`) plus options, and by default it **runs until memory runs out**
and records the result (`docs/<game>/results.*`, `solutions/<game>/`).

| option | default | meaning |
| --- | --- | --- |
| `--method auto\|compact\|bfs\|greedy\|both` | `auto` | `compact`: breadth-first search for big levels, faster and with 5 to 10 times less memory, but only for levels without portals, with not too many boxes, and with snakes that cannot grow past 8 cells ([docs/013](docs/013-2026-12-18-compact-search.md), [docs/016](docs/016-2026-12-25-fruit-in-the-compact-search.md)). `bfs`: the reference BFS, takes every level. Both prove the shortest solution. `auto`: `compact` if it can take the level, else `bfs`. `greedy`: finds a solution fast, proves nothing. `both`: `greedy`, then `auto` |
| `--bound auto\|off\|N` | `auto` | `compact` only: a solution of N moves is known, so skip states that cannot win within N. `auto` takes the shortest one in `solutions/` that replays to a win. The answer stays the shortest; fewer states are stored |
| `--memory auto\|max\|off\|GB` | `auto` | `auto` (PC in use): budget = 3/4 of the RAM free at start, leave max(4 GB, 15 % RAM) free. `max` (PC left to the solver): until max(1 GB, 3 % RAM) is left or Windows starts paging the process. `GB`, e.g. `12`: that much, with `max`'s checks. `off`: no check, and `--states` defaults to 50,000,000 ([docs/007](docs/007-2026-12-18-cli-and-memory-limit.md)) |
| `--seconds N` | none | give up after N seconds |
| `--states N` | none | give up after N stored states |
| `--threads N` | all cores | worker threads of `bfs` and `compact`; lengths and counts do not depend on it. Of several shortest solutions, `compact` may return a different one each time |
| `--progress N` | 1 (10 in batch) | progress line every N seconds; `0` silences |
| `--quiet` | off | no progress lines |
| `-v` | off | `bfs`, `compact`: also one line per completed depth |
| `--no-merge` | merging on | `bfs`: keep interchangeable snakes and identical boxes apart. By default states that differ only by swapping them are stored once ([docs/010](docs/010-2026-12-18-merging-interchangeable-objects.md)). Same answers, more states |
| `--no-record` | off | do not write the results table or solution files |

The run starts with one line of its limits, then prints progress lines and the result:

```
memory auto: budget 11.5 GB, floor 3.8 GB (free now 15.3 GB); states no limit; time no limit; 12 threads
     10s  depth 55  layer            0 of 1,064,099     stored    13,835,173    1265k/s      360 MB  free 15.1 GB
Adv_Food_Boxes             bfs       39,242,026 states    23.18 s    1080 MB  28.9 B/state  77 moves (shortest)  1RRURR...
```

Progress columns: elapsed, BFS depth and position in the layer (greedy: expanded and
open), states stored, expansions per second, the search's memory, free RAM.
A search stopped by a limit says why: `state limit ... reached`, `time limit ... reached`,
`memory limit reached (budget|free RAM|commit|paging|no room for ...)`.

Moves are `U D L R`. A digit `1`-`9` selects the snake: `1RRU2LL` means snake 1
goes right, right, up, then snake 2 goes left, left. Snakes are numbered in level
order (`show` lists them with their colours). Switching snakes is not a move. `play` and
`verify --moves` also take the arrows and coloured squares of the solution files.

## Results

The shortest solutions, readable for players: [solutions/](solutions/).
| | results | level map with unlock order |
|---|---|---|
| Snakebird | [docs/snakebird/results.md](docs/snakebird/results.md) | [level-map.md](docs/snakebird/level-map.md) |
| Snakebird Primer | [docs/primer/results.md](docs/primer/results.md) | [level-map.md](docs/primer/level-map.md) |

`solutions/snakebird/breadbox/` holds Brian Raiter's solutions, as he wrote them. Source:
his [Snakebird Shortest Solution Archive](https://www.muppetlabs.com/~breadbox/snakeboard/),
made with his solver [sbird](https://www.muppetlabs.com/~breadbox/software/sbird.html).
Each file names the page it comes from. We use them to check our results
([docs/008](docs/008-2026-12-18-breadbox-archive-cross-check.md)).

## Tests without the game

`cargo test --release` also works without the levels of one or both games. The rule tests use their own small
levels. Tests that need the game's levels, or recorded saves, print `SKIPPED` (visible
with `-- --nocapture`) and pass.

## License

The code and documentation are under the [GNU GPL v2](LICENSE). That does not cover
Snakebird and Snakebird Primer, their levels or names, which belong to Noumenon Games, nor
the solutions in `solutions/snakebird/breadbox/`, which are Brian Raiter's work.
