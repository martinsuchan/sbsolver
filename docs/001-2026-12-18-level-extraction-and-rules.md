# 001 — Level extraction and the game's rules

2026-12-18

Starts a solver for Snakebird (Steam, 2015 build), in the spirit of the Fish
Fillets solver: a faithful port of the puzzle rules plus search, no rendering.
This entry records where the level data lives, how it is extracted, and the
rules as read from the game's code.

---

## 1. The game's data

The install (`C:\Program Files (x86)\Steam\steamapps\common\Snakebird`) is a
**Unity 4.6.5** player build (Mono scripting):

- `Snakebird_Data/mainData` holds BuildSettings, the list of 66 scenes. Scene
  *N* is stored in the file `levelN-1` (mainData itself is scene 0).
- `StreamingAssets/lvlmapping.bin` maps each playable scene to its world
  ("Island levels", "Winter levels", ...): a count, then length-prefixed string pairs.
- `Managed/Assembly-CSharp.dll` holds the game logic, not obfuscated. It
  decompiles cleanly with `ilspycmd`. The decompiled source is **not** kept in this
  repo; the rules below are restated in our own words.

53 scenes have a `GridLogic` component: 51 regular levels in 6 worlds, plus
`Tutorial` and `FinalLevel`.

## 2. How a level is stored

Every grid object is a **direct child** of the GameObject that carries
`GridLogic`. Its cell is its `transform.localPosition`, rounded. The cells it
occupies are that cell plus its `IOccupier.m_Shape` list. The component on the
object says what it is:

| Component | Meaning | Occupier type |
|---|---|---|
| `StaticOccupier` only | wall tile (always 1 cell here) | Static |
| `Spike` | spike | Static (see `Blocks`) |
| `Food` (+ `StaticOccupier`) | fruit | Static |
| `WormGoal` | the goal | none |
| `Portal` (`m_EndPoint` → the other portal) | teleporter | none |
| `Snake` + `DynamicOccupier` | snake; body = child transforms, the child at (0,0) is the head | Dynamic, pushable |
| `DynamicOccupier` (+ `BoxLogic`) | box, shape from `m_Shape` | Dynamic, pushable |

`GridLogic` itself serialises `m_Width`, `m_Height`, `m_DeathY` (0, −1 or −2) and
two animation delays. Width and height only matter to cosmetic queries: **the grid
has no walls at its edges**. The only boundary is `m_DeathY` at the bottom.

A snake's body order is rebuilt at load (`Snake.Setup`): the head first, then
repeatedly the first remaining part adjacent to the previous one. The extractor
and the micro-level parser use the same greedy chaining.

## 3. Extraction

`tools/extract_levels.py <Snakebird_Data> levels` (UnityPy) writes
`levels/<Scene>.json` and `levels/index.json` (scenes in build order with object
counts), and prints an ASCII map of each level.

MonoBehaviour fields are serialised without type trees in this build, so the
script reads them raw: after the header (GameObject PPtr, enabled flag, script
PPtr, name), an `IOccupier` is `m_Pushable` (bool, aligned to 4), `m_Shape` (count
plus int pairs), `m_IsRigidShape`; a `Portal` starts with its `m_EndPoint` PPtr.

UnityPy 1.25 is installed with `--no-deps`, plus `lz4 brotli Pillow attrs tpk_ar`:
its texture dependency `etcpak` does not build for Python 3.15, and it is not
needed for this.

Checks so far: every level loads, and none of them moves while it settles at load
(`tests/levels.rs`). The game's own recorded states match (§5).

## 4. The rules

From `GridLogic`, `Snake`, `Portal`, `WormGoal`, `Spike`, `Food`, `BoxLogic`,
`DynamicOccupier`:

**A move** (`Snake.Move`, `GridLogic.TryMoveNewShape`): the head moves one cell,
and each segment takes the place of the one before it.
- The head may not enter any cell of its own snake, **including the current tail
  cell**.
- The head may not go to y ≤ deathY.
- Each new cell is checked. A wall or spike refuses the move: spikes are walls to
  a moving head. Fruit is ignored for the moving snake. A dynamic object (another
  snake, a box) is pushed. Every pushed object's shifted cells are checked the same
  way, except that **fruit also stops a pushed object**, and the moving snake's own
  old cells do not count. Finally, all moved objects' new cells must not overlap.
- Eating (`PerformMove`, `Food`, `Snake.Grow`): if the new head cell has fruit,
  it is eaten and the snake gains a segment **where its tail was before the
  move**. Only an active move eats: pushed snakes are stopped by fruit, and falling
  snakes land on it.

**Gravity** (`ApplyGravity`, `FindSupportingFall`), repeated until nothing falls:
- A dynamic object is held up by a wall, fruit, or a spike, but **spikes do not
  hold snakes**. It is also held by any dynamic object that is itself held up
  (computed to a fixed point). A snake whose head is on the **open** goal is held
  by it.
- Every unsupported object falls one cell **at the same time**. An unsupported
  object that already has a cell at y ≤ deathY is killed instead.
- A snake segment entering a spike cell kills the snake (`Spike.Entered`).

**Death** of a snake makes the game save the board and then step back one state
(`Snake.Update` → `CurrentStep--`): the fatal move is undone. For the solver a
fatal move is simply not a move. A box that falls out disappears
(`BoxLogic.Kill`) and play goes on.

**The goal** (`WormGoal`) is open once no fruit is left, and is empty air before
that. When a snake's **head** enters the open goal cell by moving, being pushed,
falling or being teleported, the snake is drawn in and leaves the board. If it
entered horizontally this happens at once, and nothing else moves until the snake
is gone. If it entered vertically, the board settles first. The level is won when
no fruit is left and every snake has left (`TakeAllFoodGoal`,
`AllSnakesInGoal`).

**Portals** come in pairs:
- When an object newly covers a portal cell (`Portal.Entered`), it is teleported
  if the other portal can take the whole object (`Accomodates`: no static or
  dynamic object in any target cell). It is placed so that the cell that entered
  lands on the exit.
- Either way the object becomes "received": the exit portal marks a teleported
  object, the entry portal marks one whose teleport failed. A received object is
  not teleported again until no part of it covers that portal (`Portal.Left`).
- Nothing else moves while a teleport is in progress.
- At load, and after an undo, a portal receives the snake that covers it
  (`LoadDone`), and nothing else.

## 5. An oracle: the game's own undo history

When the game is quit in the middle of a level, `GridLogic.OnApplicationQuit`
stores the level's whole undo history in `SavesDir/main.sav`: one board state per
completed move, from the start. `tools/decode_save.py` decodes it into JSON:
camera colour; then per transient object (snakes, fruit, boxes) its cell, its
name, its `TransformSaver` data, and for snakes the colour, the tail history and
each body part's transform; then a 16-byte hash.

That is exact ground truth with no replay tooling needed. Play a level, quit, then
decode the save, and every recorded pair of consecutive states must be one move
apart in our simulation. The first fixture
(`tests-data/saves/Double07-1.json`, 43 states; kept local since docs/011) even ends in a fatal move: the
game saved the state without the dead snake before undoing it.

## Open

- `FinalLevel` has scene objects outside the grid (fruit spawners, an outro). Its
  grid content loads like any level, but it has not been checked in the game that
  its puzzle is just this grid.
- The in-game level numbers (the map in the `LevelSelector` scene) are not
  extracted yet. Levels go by scene name.
