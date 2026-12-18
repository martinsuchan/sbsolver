# 012: Where the solver spends time and memory, and what a tailored search gains

2026-12-18

An analysis, not a change: `rust/` is untouched. We measured the current BFS, went
through what helped the Fish Fillets solver (`c:\git\ffwg\solver`, its docs
011–049), and built a prototype to test the ideas made for Snakebird. All figures
come from a Snapdragon X Elite (12 cores, 32 GB), one run at a time.

The prototype needs about **3.5 bytes per state instead of 30** and is **4–5 times
faster**. It finished both unsolved levels, each with a solution shorter than any in
Raiter's archive:

| Level | Best known | Prototype | Current solver |
|---|--:|---|---|
| 57 WIP_Hook_hard (★1) | 84 | **75**; 625.8M states, 106 s, 5.8 GB | out of memory, at least 67 |
| 62 WIP_Elevator_hard (★6) | 90 | **84**; 4.86G states, 889 s, 16.7 GB | out of memory, at least 52 |

`sbsolve verify --moves` accepts both:

```
WIP_Hook_hard      2DR3DR2RURR3R2DL3URU2LLLLUUU3LUL2RRRRUUURUUULULLLLLUUULLD1LLLUL2D3L2DLLL3L1L3L1LLLLD3LLLL2U3L2LU
WIP_Elevator_hard  3ULLL2UR1URR2U1RURUU3LLLDRRR1LUR2U3U2L1U3UL2L1UR2UU1RULL3LL2R3URRR1U3R1RR2U1R2U1RRUUL2RURRUU1L2L1L2UUL1UL3U2LLL3R2UU3R1U2RU
```

They were recorded once the search was in `rust/` (docs/013).

---

## 1. The current solver

**One thread**, ns per call:

| | HoriHangerStack_hard | FinalLevel | WIP_TowerBoxes01_hard | WIP_BadLevel |
|---|--:|--:|--:|--:|
| per expanded state | 3196 | 4903 | 4239 | 1412 |
| `Sim::step`, per tried move | 258 | 307 | 396 | 248 |
| `step`, share of the total | 65 % | 75 % | 75 % | 70 % |
| `decode` / `encode` | 50 / 37 | 61 / 39 | 56 / 36 | 61 / 29 |
| random lookup | 91 | 81 | 85 | 71 |

- **35–42 % of the tries are refused**, yet each first copies the 300-byte `State`,
  stamps every object onto the grid and clears it again. Most refusals need one look
  at the target cell.
- 36–41 % of the tries lead to a known state, mostly one that is 1–4 layers old.

**12 threads.** Workers expand, one thread inserts. Inserting already takes 21–42 %
of the run, so 12 threads give 6.2x. A faster `step` alone would soon gain nothing.

**Memory**, WIP_Elevator_hard, 31.3 bytes per state:

| | bytes | needed |
|---|--:|---|
| key | 18 | 5.8: a state fits in 46.6 bits (§3.1) |
| parent index | 4 | 0 (§3.4) |
| move | 1 | 0: a replay finds it |
| hash table (index and control byte) | 8.3 | 0: the key can live in the table (§3.2) |

When the hash table doubles, the old and the new one exist at once.

## 2. What helped Fish Fillets, and whether it applies

| Step (ffwg docs) | Gain there | Here |
|---|---|---|
| Fixed-size state, parallel expansion (019) | 1.5–2x; about 6x | done (docs/004) |
| Store in blocks, memory guard (019, 041) | no stalls | done (docs/007) |
| Merging identical objects (022) | up to 79 % of the states | done (docs/010) |
| Fast path for moves that disturb nothing (019) | 1.5–2.1x | **missing** (§3.3) |
| Undo instead of rebuilding the state (011, 046) | 1.03–1.43x | **missing** (§3.3) |
| Place numbers instead of coordinates (047) | positions 13–22 % smaller | **missing**, worth far more here (§3.1) |
| Parent-free path by replay (047: the move only) | 1 B/state | **missing**, 5 B here (§3.4) |
| Parallel insertion (open in 045–047) | never done | **missing**, natural for a BFS (§3.2) |
| A* with a lower bound | decides which levels fall | **missing**, helps (§3.5) |
| Prefetch before inserting (045) | 1.14–1.17x | about 1.05x |
| Key patching (046) | 1.10x | not needed: head and links update in two operations |
| Layout table (047) | key 12–115 → 7–8 B | no: one dense number is smaller |
| Skipping reversals (028) | 4–6 % of the expansions | no: a snake cannot step back |
| Partial-order reduction (011) | none | no: it saves edges, not states |
| Stuck-state detection (012, 020) | large on some levels | little (§4) |

## 3. What fits Snakebird in particular

### 3.1 A state is one small number

The hard levels have snakes of 3–4 cells and no fruit. A snake is then a head cell
and one of 12 or 36 shapes, and only places where it can rest count.

- **Static list.** A settled object stands on a chain of objects that ends on
  something static, and the chain is no longer than the other objects together. A
  flood fill with that limit gives every place an object can rest in.
- **Used places.** Real states use far fewer. A short search first counts them, and
  the common ones get dense numbers. A state with a rare place goes into an ordinary
  hash set under its full key, so nothing is lost.
- **Twins** are stored as a sorted set: 1 bit less for two, 2.6 bits for three.

| Level | Key now | All places | Common places |
|---|--:|--:|--:|
| 57 WIP_Hook_hard | 112 bits | 52.1 | 47.3 |
| 62 WIP_Elevator_hard | 144 bits | 60.4 | 46.6 |
| 29 BoxStacking01_easy | 128 bits | 58.5 | 43.0 |

### 3.2 An exact hash table that stores only part of the key

A reversible mix turns the key into (line, remainder). The line is the address, so
only the remainder is stored: 19–23 bits, 21–26 slots per 64-byte cache line.

- **It is exact, not a fingerprint table.** The same remainder in the same line means
  the same key, so a proof stays a proof.
- A lookup touches one cache line instead of three places in memory.
- Every thread inserts, with one lock bit per line. The serial phase is gone, and 12
  threads give 9.7x.
- States that do not fit their line go to a smaller table of the same kind. In a
  plain hash set they cost 20 bytes each, which ended the first run on level 62.
- The size is fixed from the start, so nothing doubles.

The order within a layer now depends on the threads, but the *set* of states in a
layer does not. Pinned counts must be those of complete layers.

### 3.3 Physics in place

- Refuse from the target cell before touching anything.
- Work out once per state what holds each object. A move without a push changes only
  the support of the mover and of what stands on the cells it leaves or enters. If
  everything is still held, the move is done and the grid was never written. That
  covers 32–73 % of the moves made.
- Otherwise settle in full, then restore only the objects that moved.

This takes 44–118 ns per try instead of 248–396 ns. Pushes and falls are most of what is
left, so there is more to gain.

### 3.4 No parents

- **In today's store:** states are inserted in parent order, so parent indices never
  decrease. One index per 1024 states is enough, and replaying that stretch finds the
  parent and the move. That saves 5 bytes per state. Level 57 ran out of memory about
  8M states before its end, so this alone should solve it.
- **In the prototype:** each state in the current layer carries 4 bytes that say which
  state of one middle layer it came from. Two small searches then join start, middle
  and win: under a second on five solved levels, 133 s on level 62, nothing on disk.

### 3.5 A lower bound

For each place of a snake: the fewest moves until its head is at the goal, if any move
could step or push it, and it could stop falling anywhere. A state's bound is the
largest over its snakes. On the complete graphs of 12 levels it never exceeded the
true distance. It averages only 13–46 % of it, but a BFS keeps many of its states in
the last layers, and that is where it cuts:

| Level | BFS | To prove nothing is shorter | |
|---|--:|--:|--:|
| 29 BoxStacking01_easy | 73.0M | 16.5M | 4.4x |
| 40 WIP_TowerBoxes01_hard | 14.2M | 4.7M | 3.0x |
| 60 HoriHangerStack_hard | 16.5M | 5.6M | 3.0x |
| 59 WIP_TrapHat | 136.8M | 82.4M | 1.7x |

It needs a known solution length. Every level has one (docs/008).

## 4. What does not pay

- **Dead-end detection.** On those 12 graphs, 47–84 % of the states can still win, so
  a perfect detector saves at most about 2x. The static test finds at most 1.1 %.
- **All visited states on disk**, merged after every layer: hundreds of GB of writes per
  run. Not needed with §3.2.
- **Fingerprints** instead of keys: smaller still, but a collision silently loses a
  state, and "proven" would no longer be true.
- **`target-cpu=native`**: no measurable change.

Not measured: large pages for the table (Windows needs the "lock pages in memory"
right), PGO (crashed on ARM64 in ffwg docs/045), a support table per object pair to
speed up pushes and falls, and packing remainders in fractions of a bit (up to 5 %).

## 5. Prototype results

It covers levels without fruit and portals, which includes all the hardest ones.

| Level | Current | Prototype | With the bound | B/state |
|---|--:|--:|--:|--:|
| 29 BoxStacking01_easy | 41.8 s | 9.5 s | 2.4 s | 30.3 → 3.5 |
| 59 WIP_TrapHat | 96.7 s | 20.0 s | 12.7 s | 29.0 → 8.7 |
| 60 HoriHangerStack_hard | 7.8 s | 1.8 s | 0.7 s | 31.0 → 4.4 |
| 62 WIP_Elevator_hard | – | – | 889 s | 31.3 → 3.4 |

Level 59 ran with a half-empty table, so its figure can still fall. Level 62 also needed
244 s to count the common places.

**Checks:**

- 138 million moves on 19 levels gave the same outcome and state as `Sim::step`. The
  final version repeated 86 million of them on 10 levels.
- On 17 levels, up to 137M states, *every* layer has the size the current solver finds.
  So do the 31 layers of levels 57 and 62 that its logs show.
- Level 62 was searched twice, with bounds 89 and 84. Both gave 84.

**A trap for the port.** The first version had every solution length right and still
lost up to 0.1 % of the states on three levels. Six levels have boxes with a **gap** in
their shape, and the static list had assumed connected ones. Only comparing the layers
showed it. A place outside the list must stop the program.

## 6. Proposed order

1. In today's code: no parents or moves in the store, and refuse before copying.
2. The tailored search in `rust/` for levels without fruit and portals. Today's BFS stays
   as the reference, and a test compares every layer.
3. Solve 57 and 62 with it, so that they enter the results record.
4. Fruit: a snake's length joins its place, and the fruit mask joins the key. Levels with
   portals are all solved in under a second and can stay as they are.
5. Faster pushes and falls.

## Open

- **Play both new solutions in the game.** In 57, snake 1 leaves by being pushed into the
  goal, as in Raiter's own solution. In 62, every snake leaves by its own move.
- Snellman also has 75 for level 57, but 90 for level 62.
- The lower bound takes one snake at a time. One that also counts what must be climbed or
  stacked could cut much more.
