# 006: External solvers and a cross-check of our results

2026-12-18

We searched the web for published shortest solutions or other Snakebird solvers.
We found no hall of fame of shortest solutions. (One exists: Brian Raiter's
archive, docs/008, which agrees with our maps where Snellman's do not.) Two open-source solvers and one
TAS publish move counts. One of the solvers covers every level, and its numbers
cross-check ours.

---

## 1. Sources

| Source | What it is | Move counts |
|---|---|---|
| [jsnell/snakebird-solver](https://github.com/jsnell/snakebird-solver) (Juho Snellman, 2018, C++) | BFS with state compression and canonicalisation; blog post [Optimizing breadth first search](https://www.snellman.net/blog/archive/2018-07-23-optimizing-breadth-first-search/) | Every level: `levelNN.cc`, `levelstar1..6.cc` and `levelvoid.cc` each end with `EXPECT_EQ(<moves>, search(...))` |
| [apocalyptech/snakebirdsolver](https://github.com/apocalyptech/snakebirdsolver) (Python, last updated 2021) | BFS/DFS; also covers Snakebird Primer | README lists moves for 14 solved levels. Levels 19, 29, 40 and 45, five star levels and the final level ran out of memory (9 GB) |
| [TASVideos #9545](https://tasvideos.org/9545S) (keylie, 2025) | Speedrun TAS, solver forked from apocalyptech ([clementgallet/snakebirdsolver@speedrun](https://github.com/clementgallet/snakebirdsolver/tree/speedrun)) | Optimises real time, not moves. Uses *double moves* (no gravity between two moves), *death cancel* and a fruit glitch. **Not comparable** with our move counts |

Snellman's level maps come from apocalyptech, who transcribed them by hand. Ours
are extracted from the game's files.

Snellman orders levels by in-game number, so his `levelNN` is our level `NN`. His
`starK` is our level `56+K`, and `levelvoid` is FinalLevel (52). We checked the
star mapping against the maps of star4 and the final level, and against the
snake counts.

## 2. Cross-check against Snellman's expected move counts

- **46 of the 48 levels solved by both agree exactly.** This covers every main
  level 0–45 except 29 (unsolved by us) and 40.
- **Level 40, WIP_TowerBoxes01_hard:** we have 49 (proven), Snellman has 51. The
  two maps differ below the snakes. In the transcription the pillar under the
  snakes is three cells tall and the void is one row lower. In the game data the
  pillar is one cell tall.
- **FinalLevel:** we have 79 (proven), Snellman has 52. The maps differ in many
  places. The game data has single tiles with gaps, and walls above the
  transcription's top border. The transcription has solid blocks and a tall
  pillar under the right-hand spike. Spike, pillar and goal also sit one column
  further right in the game data.
- **Star4 (60, HoriHangerStack_hard):** we have 40, Snellman has 44. The two
  maps are identical. This level was solved later the same day, by the memory-limited
  BFS of docs/007: 157M states, 75 s, 4.2 GB.
- **Not yet solved by us:** level 29 = 45 moves, star1 (57, WIP_Hook_hard) = 75,
  star3 (59, WIP_TrapHat) = 63, star6 (62, WIP_Elevator_hard) = 90. These numbers
  are targets. They are not proven for our maps until our own BFS finishes.

### What the three shorter solutions have in common

In each of our three shorter solutions, one snake **leaves through the goal by
being pushed into it** by another snake:

| level | move | ours | Snellman |
|---|---|---|---|
| star4, HoriHangerStack_hard | 39 | 40 | 44 |
| 40, WIP_TowerBoxes01_hard | 48 | 49 | 51 |
| FinalLevel | 78 | 79 | 52 (different map) |

The game does this. `WormGoal.Entered` is a cell-entered callback that the grid
fires for every object moved into the goal cell, pushed objects included. It
checks only that the object is a snake and that its position (the head) is the
goal. Micro test: `a_snake_pushed_into_the_goal_leaves`.

We tried turning pushed exits off (a temporary switch, since removed). That gave
42 on level 40 and 41 on star4, not 51 and 44. A pushed snake that does not
leave stays on the open goal, which holds it up, and that opens other routes.
So "no pushed exits" is not Snellman's model either. **What differs is still
unknown.** The simplest check is to play our 40-move star4 solution in the
game: the map is identical, so the game decides between 40 and 44.

*Answered in docs/008:* Raiter's archive has solutions checked in the game with
40, 49 and 79 moves. Each uses a pushed exit on the same move as ours.

Agreement on 46 levels, which include boxes, portals and fruit, is independent
evidence for the rules in docs/001 §4. Our save oracle covers only snakes, walls
and death. In both disagreements the maps differ, so the rules need not.
Playing our 49-move level-40 solution and our 79-move FinalLevel solution in the
game would settle which map is right.

## 3. Why Snellman's search fits where ours does not

His README: star4 needs about 36M visited states "in its original state" but only
3.3M after canonicalisation. Canonicalisation stops tracking object identity:
snakes of the same length and boxes of the same shape are interchangeable. Our
BFS on star4 reached depth 39 at 150M states, five moves short of 44. Star4 has
three identical two-cell boxes and two snakes of length 3, so canonicalisation
could save up to 3!·2 = 12×. That matches the 36M → 3.3M ratio.

His largest run visited 4.6G states, using compressed on-disk layers.

## 4. Open

- ~~Canonicalise identical boxes and snakes in `key.rs`.~~ Done in docs/010.
- ~~Play star4 (40 moves), level 40 and FinalLevel in the game.~~ Settled by
  Raiter's in-game-checked solutions (docs/008).
