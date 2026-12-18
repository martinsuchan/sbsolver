# 002 — Physics port (Rust) and its tests

2026-12-18

The rules of docs/001 as a Rust library (`rust/`, crate `sbsolve`), with the
tests that pin them down.

---

## 1. Language

Rust, as in the Fish Fillets solver (`ffsolve-rs`). There it beat the C# port
and became primary, so this effort starts there. It uses the same toolchain pin,
1.100.1. Dependencies: `serde`/`serde_json` (level JSON), `hashbrown` and
`rustc-hash` (state store).

## 2. Model

- **Level** (`level.rs`): the JSON (or a micro level written in ASCII) laid onto a
  dense grid. A cell is a `u16` index; directions are ±1 and ±width.
  - The grid adds a margin of (total snake length incl. all fruit + box extents
    + 3) on the sides and top. Below, it extends 3 rows under deathY. No object can
    get that far.
  - The outermost ring is `BORDER`: it acts as a wall, but every contact is counted
    (`Sim::bounds_hits`). A nonzero count means the margin was too small, and the
    corpus test asserts zero.
  - Per-cell flags: `WALL SPIKE FRUIT GOAL PORTAL BORDER DEAD` (DEAD = game y ≤
    deathY).
- **State** (`physics.rs`):
  - each snake's cells, head first (empty once it has left);
  - each box's anchor cell (`None` once it has fallen out);
  - the remaining fruit as a bitmask;
  - per portal, the object it is receiving.

  Portals and the goal are not occupiers, as in the game.
- **Sim::step(state, snake, dir)** returns `Invalid` (refused), `Dead` (the
  game would undo it), `Moved(state)` or `Won(state)`.
  - It runs the move with its pushes.
  - Then cell notifications: spike, goal, portal enter/leave.
  - Then eating and growth.
  - Then the resolve loop: pending teleports, the goal exit (horizontal at once,
    vertical after the board settles), gravity ticks with kills and
    notifications, until the board is still.
- An occupancy array (object id + 1 per cell) mirrors the state during a step and
  is cleared afterwards, so a `Sim` can be reused without reallocating it.

## 3. Deliberate simplifications

The game resolves a move across many frames, and some of its notifications depend
on the order in which Unity updates objects within a frame. The port fixes an
order instead:

1. **Order within one move or one gravity tick.** The game moves objects one by
   one: pushed objects in hash-set order and then the moving snake, or falling
   objects in update order. It checks a portal's exit against the grid at that
   instant. The port first moves all objects and then sends the notifications in
   ascending object id (pushed objects, then the mover), checking against the
   final positions. The two differ only if a pushed or falling object enters a
   portal whose exit area holds cells that another object leaves or enters in the
   same move or tick.
2. **Several teleports at once.** They run in order. If their targets collide, the
   game would overlap two objects. The port refuses the move and counts it in
   `Sim::quirks`.
3. **Growth into an occupied cell.** If something was pushed into the cell the
   tail just left, the game overlaps it with the new segment. The port refuses the
   move (`quirks`). It needs a box shape that reaches behind the snake.
4. **A stale "receiving" reference.** When an object leaves the board, the game
   keeps it as a dangling reference. That behaves exactly like "none" for every
   rule, so the port stores none, which also keeps equal states equal.
5. **Undo.** After an undo, the game re-derives a portal's receiving object from
   snakes only (`LoadDone`). The port models play without undos, which is all a
   solution needs.

`quirks` and `bounds_hits` are reported by every search. So far both are 0
everywhere.

## 4. Tests

`cargo test --release` in `rust/`, about a second:

- `tests/rules.rs`: 26 tests, one per rule, on micro levels.
  - Moving, self-collision, the tail and the neck, walls and spikes, the death line.
  - Settling at load, overhanging, support by fruit and by another snake.
  - Spikes kill snakes and hold boxes; a box falling out disappears.
  - Push chains, a wall or fruit stopping a push, pushing a snake up.
  - Growth at the old tail, the closed goal, leaving horizontally and by falling,
    all snakes must leave.
  - Teleporting; a blocked exit with the receiving rule.
  - Key round trip, BFS shortest and unsolvable, greedy vs BFS.
- `tests/save_oracle.rs`: for every `tests-data/saves/*.json`, the start state
  equals the game's recorded start. Each recorded transition must follow from
  exactly one resulting state of a single move, or be the game's record of a fatal
  move at the end. The first fixture, Double07 (42 transitions, two snakes, one
  death), passes.
- `tests/levels.rs`:
  - all 53 levels load with nothing unsupported, a goal, no movement on load and
    no bounds hits;
  - every file in `solutions/` replays to a win with the length in its header.

### Adding oracle fixtures

Play some moves of a level in the game and quit from inside the level. Then run:

```
python -I tools/decode_save.py "C:\Program Files (x86)\Steam\steamapps\common\Snakebird\SavesDir\main.sav" tests-data\saves\<Level>-<n>.json
```

Then run the tests. A failure names the first recorded state no single move
reaches, and prints our state next to the game's. Fixtures for levels with
**boxes and portals** are the most valuable, because nothing has checked those
rules against the game yet.

The fixtures are the game's data, so `tests-data/saves/` is not in git (docs/011).
Create the folder first. Without fixtures the oracle test is skipped.

## Open

- Oracle coverage: so far only snakes, walls and death (Double07). Boxes,
  portals, fruit, spikes and the goal are checked only against the decompiled
  code.
- The port allocates in the hot path (cloned states, per-step vectors). That is
  fine for now; profile it once the search needs it.
