# 003 — Search, the results record and first results

2026-12-18

Two searches on top of the physics port (docs/002). The results go into a
record, and the solutions into files. With docs/004's speed-up applied, **48 of
the 53 levels have a proven shortest solution**. The other 5 have none yet.

---

## 1. Searches (`search.rs`)

- **State store.** Fixed-length keys (`key.rs`) are kept in one byte arena:
  - per snake: head cell, length and 2 bits per link;
  - per box: anchor cell (0xFFFF once it is gone);
  - the fruit bitmask, and one byte per portal for its receiving object.

  Alongside the keys: a parent index (u32), the move (u8), and a `hashbrown`
  table of indices (FxHash over the key bytes). That is 30–49 bytes per state
  all in, depending on the level.
- **BFS** expands layer by layer and checks for a win when a successor is
  generated. A solution of length d+1 found while expanding layer d is
  therefore shortest. If the reachable space runs out without a win, the level
  is proven unsolvable under these rules; no level is.
- **Greedy best-first** orders states by an inadmissible estimate: 6 × (fruit
  left + snakes left), plus each snake's Manhattan distance to the nearest fruit,
  or to the goal once the fruit is gone. It is serial. It finds *a* solution fast
  on 47 levels, but it gets lost in the box-stacking levels, where progress means
  building something first.

Moves are the snake steps only: `U D L R`, with digits selecting the snake
(`moves.rs`). Switching snakes costs nothing; that matches the game, where
switching is not a move.

## 2. The record

`sbsolve solve <level|all> --method bfs|greedy|both --record` merges each result
into `docs/results.csv` and regenerates `docs/results.md`:

- **Best** is the shortest known solution, saved in `solutions/<Level>.txt`. The
  file's header says whether it is proven.
- **Proven** is set only by a completed BFS.

Rows follow the game's level numbers (the level map, docs/005), not scene names.
`tests/levels.rs` replays every solution file. `sbsolve verify all` does the same
from the command line.

## 3. Results

Two runs: greedy over all levels (60 s each), then BFS over all levels with a
150 M-state, 600 s limit (14 minutes in total on 12 cores):

- **48 levels proven shortest**, every main level 0–45 except 29, plus the final
  level and two of the six star levels. The hardest ones solved:

  | Level | States | s | Shortest |
  |---|--:|--:|--:|
  | 52 FinalLevel | 41,241,771 | 56.5 | 79 |
  | 45 Adv_Food_Boxes | 39,242,026 | 20.2 | 77 |
  | 40 WIP_TowerBoxes01_hard | 33,199,635 | 42.8 | 49 |
  | 19 Food07_hard | 14,342,053 | 18.0 | 47 |

- **Greedy's solutions** are often far from shortest: Food07_hard 156 vs
  47, Adv_Food_Boxes 174 vs 77, WIP_Box02 142 vs 35.
- **Unsolved:** 29 BoxStacking01_easy, and the star levels 57 WIP_Hook_hard,
  59 WIP_TrapHat, 60 HoriHangerStack_hard and 62 WIP_Elevator_hard. All have
  boxes, and BFS hit 150 M states on each. Greedy finds nothing on them either.
- `bounds_hits` and `quirks` are 0 on every level.

"Proven" means shortest **under the port's rules**. Those rules are checked
against the game's own recorded play only for snakes, walls and death so far
(docs/002, open).

## Open

- **The five unsolved box levels.** Finding any solution needs a better guide than
  greedy: for example a weighted A*, a heuristic for the height still to climb,
  or BFS within a memory budget large enough to reach them. Proofs need more
  states per GB (docs/004, open).
- **A lower bound** (admissible heuristic) for A*, which would shrink the
  proofs. For example: each remaining fruit needs a head move, and each snake
  needs at least its distance to the goal.
- **Checking the solutions in the game.** Typing a few of them in, especially
  for box and portal levels, would test the port where the oracle has no
  fixtures yet.
