# 016: Fruit in the compact search

2026-12-25

The compact search (docs/013) now takes levels with fruit. Only levels with portals, and
those where a snake could grow past 8 cells, are still left to the reference BFS. It was done for
Primer's level 69, the last one without a solution.

## How it works

Eating changes two things: the fruit is gone, and one snake is a cell longer. Each
combination of the fruit left and the snakes' lengths is a **phase**. Within one phase, a level
is like a level without fruit, so everything from docs/013 still holds there:

- `Places::phases` lists every phase that eating in any order could lead to. Level 69
  has three: the fruit is there, or it was eaten by the short snake or by a long one.
- The places of a snake depend only on its length, so all phases share them. Eating leads from
  a place of one length to a place of the next, and the list of places follows these moves too.
- A key is the state's number within its phase, plus the keys of all phases before.
- `Board` works with the flags of the phase it is in. Fruit there holds things up and stops
  pushed objects like a wall, and the goal is closed while any is left.

Two cases need care:

- **A head already in the goal when it opens.** The snake hangs there and does not leave, as only
  entering the open goal makes it leave.
- **Snakes that have left.** The reference does not remember how long they were, so two
  phases can describe one state. `Places::reseat` always picks the same one.

A level without fruit has one phase and is searched as before, up to about 10 % slower
(level 29: 8.2 to 9.3 s before, 8.7 to 9.3 s after).

## A lower bound that counts the meal

With `--bound N` the search skips states that cannot win in N moves. Until now, that looked
at how far each snake is from the goal. While fruit is left, some snake must also go and eat
it, then leave. The smallest number of moves for that over all snakes is a bound as well.

## Checks

- On 45 levels of both games with fruit, *every* layer has the size `search::bfs` finds. 42 of
  them are now in `tests/compact.rs`; the others are larger (up to 33 million states).
- The in-place physics agrees with `Sim::step` on every move tried on 38 Snakebird and
  over 60 Primer levels.
- The new bound never exceeds the true number of moves left, checked on whole state graphs.
- A micro level contains the head hanging in the goal.

## Level 69

**48 moves, proven shortest**, so all 76 levels of Primer now have a solution proven shortest.
On the notebook (12 threads, 32 GB):

| Search | States | Time | Memory | Result |
|---|--:|--:|--:|---|
| Reference BFS (docs/015) | 372.9M | 300 s, stopped | 10.4 GB | at least 20 moves |
| Compact, `--bound 40` | 577.3M | 125 s | 3.8 GB | none within 40 moves |
| Compact, `--bound 60` | 1,251.8M | 382 s | 10.5 GB | 48 moves |

No solution was known, so both bounds were guesses. That is safe: a solution found within a
bound is still a shortest one. The layers are largest at depth 21 (116 million states),
shrink to one million at depth 40 and then grow again. About 60 s of the last run went into
rebuilding the path.

## Open

- Play the solution of level 69 in the game.
- Levels with portals stay with the reference BFS. All are solved in under a second.
