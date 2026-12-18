# 005 — Level numbers, the level map and how levels unlock

2026-12-18

Closes docs/001's open point on in-game numbering, and answers two questions:
are the `WIP_*` scenes real levels, and in what order do levels unlock?

---

## 1. Source

The `LevelSelector` scene holds the map. Its `LevelGrid` object has one child
per level, and each child carries a `LevelNode` with these serialised fields:

- `m_Level`: the scene name;
- `m_Number`: the number drawn on the map;
- six GameObject references;
- `m_DefaultUnlocked` and `m_SpecialUnlock`.

The child's integer local position is its cell on the map grid. `LevelGrid`
serialises `m_FinalLevel` and `m_FinalRequiresCompleted`, a list of scene names.

- `tools/extract_level_map.py` writes `levels/map.json`.
- `tools/extract_levels.py` now also stores each level's `number`, and sorts
  `levels/index.json` by it. The solver, the results table and the tests all
  follow that order.
- `tools/render_level_map.py` draws `docs/level-map.svg` and `docs/level-map.md`
  from the map and `docs/results.csv`.

## 2. Unlock rules (`LevelNode.DoUnlocks`, `LevelGrid.Start`)

- Tutorial (0) is unlocked from the start.
- Finishing a level unlocks its four orthogonal neighbours on the grid, unless a
  neighbour is a special-unlock node. The numbers are only labels: any path
  through the grid from the Tutorial is a valid play order.
- FinalLevel (52) is the only special-unlock node. It opens when all six star
  levels are done: 57 WIP_Hook_hard, 58 Food04_hard, 59 WIP_TrapHat,
  60 HoriHangerStack_hard, 61 Teleporter02_Hard and 62 WIP_Elevator_hard. Those
  sit at the edges of the map and unlock through their neighbours like the rest.
- A node whose scene cannot be loaded is hidden (`Start`). All 53 can be loaded.

Numbers: 0–45 are the main levels, 52 is the final level, 57–62 are the star
levels. Nothing uses 46–51 or 53–56.

## 3. The WIP levels are real levels

All 17 scenes named `WIP_*` or `Wip_*` are ordinary nodes on the map, numbered
22–27, 30–31, 37–40, 57, 59 and 62. They are also listed in BuildSettings and in
`lvlmapping.bin`, which assigns them to worlds. The worlds also count towards
the "Complete all <world>" achievements. The prefix is the developers' working
name and was never changed; nothing in the build marks these levels as unused.

## 4. Unsolved levels on the map

The five levels still without a solution (docs/003) are 29 and four of the six
star levels. So our solutions reach every level that the final level does not
depend on, but the final level itself needs all six star levels.
