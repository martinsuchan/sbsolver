# 010: Interchangeable snakes and boxes are stored once

2026-12-18

## Why

BFS ran out of memory on levels 29, 57 and 62 (docs/008 §3). Many stored states
differed only in which of several equal objects stood where. Snellman's solver
merges such states (docs/006 §3).

## What is merged

Two states get one key when they differ only by renumbering:

- **Snakes.** The rules never look at a snake's colour, and the goal takes any
  snake. A state is therefore a *set* of bodies. The body includes head, shape and
  length, so a snake of length 3 never stands in for one of length 4 in the same
  place. Starting lengths do not matter: a snake of 3 that has eaten equals one
  that started with 4.
- **Boxes** with the same cell offsets and the same pushable flag.

`Codec` (`src/key.rs`) sorts the snake records, and the anchors within each
group of identical boxes. The key size is unchanged.

**Levels with portals are not merged.** If one object leaves a portal in the same
step as another enters it, the lower id is handled first and decides what the
portal ends up receiving (`Sim::after_move`). Ids matter there. All portal levels
were already proven.

A stored state names snakes by slot, not by the level's numbers.
`Run::solution` replays the path from the start and maps each slot to the snake
standing in it. It returns an error if the result does not win.

`--no-merge` turns merging off.

## Checks

- `tests/merging.rs`: on random walks through every level that merges anything,
  the renumbered state and the concrete one have the same outcome for every
  move. Shortest lengths are the same with merging on and off.
- `tests-data/bfs-baseline.csv` has a new column, `unmerged`. It equals the old
  counts, so the rules did not change.
- All 50 levels proven before were solved again with merging. Every length
  agrees.

## Results

| Level | States before | States now | Time before | Time now |
|---|--:|--:|--:|--:|
| 59 WIP_TrapHat | 273.0M | 138.8M | 203 s | 108 s |
| 60 HoriHangerStack_hard | 157.4M | 17.0M | 75 s | 7 s |
| 52 FinalLevel | 41.2M | 7.0M | 57 s | 13 s |
| 45 Adv_Food_Boxes | 39.2M | 32.9M | 20 s | 17 s |
| 40 WIP_TowerBoxes01_hard | 33.2M | 14.7M | 43 s | 7 s |

The two levels this was written for, with `--memory max`:

| Level | Before | Now |
|---|---|---|
| 29 BoxStacking01_easy | at least 44; out of memory at 662.7M states, 18.4 GB | **45 moves, proven**; 76.0M states, 109 s, 2.2 GB |
| 62 WIP_Elevator_hard | at least 44; out of memory at 664.8M states, 19.7 GB | at least 52; out of memory at 643.8M states, 703 s, 19.2 GB |

51 of 53 levels are proven. `docs/results.csv` keeps the figures of the recorded
runs, so most rows still show counts from before merging.

## Open

- **62 (★6).** Layer 51 has 84.6M states and each layer is still about 12 %
  larger than the last, with 90 moves as the known length. A plain BFS in RAM
  will not get there. It needs an admissible lower bound (A*), or layers on disk.
- **57 (★1).** Merging saves at most 2× here (one box, snakes of 3, 4 and 4).
  Not run again yet. The bound is 39 and the known length is 84.
