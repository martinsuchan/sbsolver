# 008: Brian Raiter's shortest-solution archive as a reference

2026-12-18

docs/006 said that no hall of fame of shortest Snakebird solutions exists. One
does: Brian Raiter's [Snakebird Shortest Solution Archive](https://www.muppetlabs.com/~breadbox/snakeboard/).
It holds one solution for each of the 53 levels. The solutions were found with
his solver [sbird](https://www.muppetlabs.com/~breadbox/software/sbird.html) and
checked in the game.

The archive counts moves as we do: one step of a snakebird is one move, and falls
and switches are free. A bold **?** marks a solution that is not known to be
minimal. Raiter says the others are proven minimal. In the index HTML the **?**
is on ★1, ★3 and ★6.

---

## 1. Import (`tools/import_breadbox.py`, `solutions/breadbox/`)

Each archive file is a header `Level: <label> (<moves>)` and a stream of arrows
(U+1F808–1F80B). A coloured square (red, blue, green) marks where the active
snakebird changes. Level `N` is our level `N`, `star K` is our level `56+K`, and
`final` is FinalLevel (52), as in docs/005 and docs/006.

*Corrected in docs/014:* the colours do follow the game's snakes, the files are now named
by level number and copied as they are, and the importer no longer guesses colours.

The archive's colours do not follow the game's snake colours. For example, red is
our snake 3 in WIP_Hook_hard. The importer tries every assignment of colours to
our snake numbers and replays each one with `sbsolve verify --moves`. Exactly one
assignment wins in each of the 53 levels. It is stored in the file header
(`# archive colours: ...`).

To re-import, download `index.html` and the `level-*.txt` files into one folder,
then run:

```
python -I tools/import_breadbox.py <folder>
```

`solutions/breadbox/<Level>.txt` uses our solution format. `sbsolve verify` and
`tests/levels.rs` replay these files along with `solutions/`.
They are reference solutions only. Since docs/009 they
count towards the `best` column of `results.csv`. They never count towards
`our`, `proven` or `bound` (CLAUDE.md). After re-importing, run `sbsolve results`.

## 2. Results

- **All 53 archive solutions replay to a win in our simulator**, with the move
  counts the archive states. A solution that is replayed and checked in the game
  is an end-to-end oracle for our physics. It covers boxes, portals and fruit,
  which the save oracle (docs/002) does not. It also covers the four levels we
  have not solved.
- **All 49 levels we have proven agree on the length.** Two of them settle the
  disputes in docs/006:

  | Level | Ours (proven) | Archive | Snellman |
  |---|--:|--:|--:|
  | 40 WIP_TowerBoxes01_hard | 49 | 49 | 51 |
  | 52 FinalLevel | 79 | 79 | 52 |
  | ★4 = 60 HoriHangerStack_hard | 40 | 40 | 44 |

  ★4 was proven by our BFS today with 157,397,846 states. It was the last level
  to finish, and it agrees with the archive.
- **The archive confirms the pushed exit (docs/006 §2).** In all three of these
  levels, the archive's solution also leaves one snake through the goal by
  pushing it in with another snake. This happens on the same move as in ours: move
  39 on ★4 (snake 2 moves, snake 1 leaves), move 48 on level 40 (the same), and
  move 78 on FinalLevel (snake 2 moves, and snakes 2 and 3 leave). Raiter checked
  these solutions in the game, so the game allows a pushed exit. Snellman's 44 on
  ★4, whose map is identical to ours, therefore comes from his rules, not from
  the level. On level 40 and FinalLevel, the archive matches the maps extracted
  from the game, not Snellman's transcriptions.
- Our move strings are identical to the archive's in 9 levels. In the other 40
  levels they differ but have the same length, so the shortest solutions are not
  unique.

## 3. The four levels we have not solved

The archive gives upper bounds that our simulator accepts:

| Level | Archive | Marked ? | Snellman | Our BFS so far |
|---|--:|:-:|--:|---|
| 29 BoxStacking01_easy | 45 | no | 45 | 150M states, no solution |
| ★1 = 57 WIP_Hook_hard | 84 | yes | 75 | 150M states, no solution |
| ★3 = 59 WIP_TrapHat | 63 | yes | 63 | 150M states, no solution |
| ★6 = 62 WIP_Elevator_hard | 90 | yes | 90 | 150M states, no solution |

A complete BFS on ★1, ★3 or ★6 would answer an open question in the archive. On
★1, a solution shorter than 84 would be a new record. Snellman's 75 for ★1 is not
evidence of one. On two other levels his maps differ from the game data, and on
★4 his rules do.

### Update, same day: runs with `--memory max`

About 21 GB of RAM was free at the start.

| Level | Result | States | Time | Memory |
|---|---|--:|--:|--:|
| 29 BoxStacking01_easy | at least 44 moves (archive: 45) | 662.7M | 640 s | 18.4 GB |
| ★1 = 57 WIP_Hook_hard | at least 39 moves (archive: 84 **?**) | 782.2M | 841 s | 19.3 GB |
| ★3 = 59 WIP_TrapHat | **63 moves, proven shortest** | 273.0M | 203 s | 7.5 GB |
| ★6 = 62 WIP_Elevator_hard | at least 44 moves (archive: 90 **?**) | 664.8M | 1329 s | 19.7 GB |

The archive's 63 for ★3 is minimal under our rules, so its **?** can go. The other
three runs stopped on memory.

## 4. Open

- Prove ★1 and ★6. Level 29 was proven at 45 the same day, once interchangeable
  objects were merged; ★6 now has a bound of 52 (docs/010).
- Report the results to the archive: all 53 solutions replay in an independent
  simulator, and ★3 is proven minimal.
