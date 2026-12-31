# 013: The compact search, and the last two levels

2026-12-18

The prototype of docs/012 is now part of `sbsolve`, as a second breadth-first search in
`rust/src/compact/`. With it the last two levels are solved, so **all 53 levels now have
a solution proven shortest**:

| Level | Best known before | Now | States | Time | Memory |
|---|--:|--:|--:|--:|--:|
| 57 WIP_Hook_hard (★1) | 84 (Raiter) | **75** | 613.6M | 133 s | 3.3 GB |
| 62 WIP_Elevator_hard (★6) | 90 (Raiter, Snellman) | **84** | 3,922.7M | 697 s | 13.9 GB |

Snellman's solver also expects 75 moves for level 57, on a map transcribed by hand
(docs/006). We know of no solution of level 62 shorter than 90 before this one.

Both were solved on a Snapdragon X Elite (12 cores, 32 GB) with `--memory max`. Level 57
used the known 84 moves as its bound, level 62 was run with `--bound 84`, the length the
prototype had found.

## Use

`solve` picks the search itself (`--method auto`): `compact` for levels without fruit and
portals, with snakes of at most 8 cells, and the old BFS for all others. `--method bfs`
runs the old one on any level. It stays the reference.

`--bound auto` takes the shortest solution in `solutions/` that replays to a win, and the
search then skips states that cannot win within that many moves (docs/012 §3.5). A
solution found this way is still proven shortest. If none is found, the result says only
"no solution within N moves" and is never recorded as a proof that there is none.

## What is in `src/compact/`

| File | Content |
|---|---|
| `places.rs` | where each object can rest, numberings that make a state one integer, the lower bound |
| `board.rs` | the rules, worked in place on one loaded state |
| `table.rs` | the exact hash tables that store only part of each key |
| `mod.rs` | the search over layers, growing the tables, rebuilding the path |

## What changed from the prototype

- **Nothing to tune by hand.** The main table starts below 4 MB and grows fourfold until it
  takes 70 % of the free memory. The prototype needed its sizes on the command line.
- **Common places are learned while growing.** Each time the table grows, the places used
  by the states so far are counted and numbered anew. The choice weighs shorter keys
  against states left outside. This replaces the separate first run, which took 244 s on
  level 62.
- **States outside the main table** (a rare place, or a full line) go to further tables
  under their full key, added as needed. On level 62 that is 4 % of the states.
- **The path needs no stored layers.** The search gives one state in the middle of the
  path; smaller searches then halve each part until only single moves are left. The
  lower bound works towards any state, not only the exit, and keeps them small.
- **Less `unsafe`.** Two places are left: allocating zeroed memory and the prefetch hint.

## Comparison with the reference

Both searches of this version, `--memory max`, one run each:

| Level | Reference BFS | Compact, no bound | Compact, `--bound auto` |
|---|--:|--:|--:|
| 40 WIP_TowerBoxes01_hard | 7.1 s, 318 MB | 2.3 s, 63 MB | 1.6 s, 53 MB |
| 60 HoriHangerStack_hard | 7.8 s, 502 MB | 2.0 s, 66 MB | 0.9 s, 54 MB |
| 29 BoxStacking01_easy | 40.6 s, 2,194 MB | 10.0 s, 860 MB | 2.9 s, 219 MB |
| 59 WIP_TrapHat | 97.3 s, 3,826 MB | 20.4 s, 848 MB | 15.1 s, 830 MB |

By default that is 5 to 14 times faster with 5 to 10 times less memory. The figures are the
most memory the compact search held at once. They depend on how full its last table is: on
level 62 it came to 3.7 bytes per state, where the old BFS needs 31.

## Checks

- `tests/compact.rs` compares over two million moves with `Sim::step`, and the size of
  *every* layer with `search::bfs` on 12 levels. It repeats this with tables so small that
  they overflow, and with 3, 4 and 8 threads.
- The four levels above were compared in one separate run: all their layers are equal too.
- Level 57 without a bound, and level 62 with bound 84, have the same layers as the
  prototype found (74 and 83 layers compared).
- The lower bound is checked against true distances on the whole graphs of six levels.
- Every solution is rebuilt with the reference physics, which also has to see it win.

## Open

- **Play both new solutions in the game**, then they could be sent to Raiter, whose archive
  marks both levels as not proven minimal (docs/008).
- Fruit (docs/012 §6). All levels with fruit are solved, so this would only save time.
  *Done in docs/016, for a level of Primer.*
- Of several shortest solutions the compact search may return a different one each run.
