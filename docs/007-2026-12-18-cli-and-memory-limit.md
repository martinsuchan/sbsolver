# 007: `solve` runs like `ffsolve solve`: until memory runs out

2026-12-18

## Why

`sbsolve solve` stopped at a guessed state count (`--max-states`, 50M by
default) and a time limit (600 s), and it wrote results only with `--record`.
It printed nothing while it ran, unless `-v` was given, and then only one line
per BFS depth. What a long run actually runs out of is memory. The Fish Fillets
solver (`c:\git\ffwg\solver`, its docs/041) already stops on memory, so
`sbsolve` now does the same.

## What changed

- **CLI**: `solve <level> | --all | --levels-list a,b,c` with these options
  (README, *Use*):
  - `--method bfs|greedy|both`
  - `--memory auto|max|off|GB`, default `auto`
  - `--seconds N` and `--states N`, no limit by default
  - `--threads N`
  - `--progress N`: 1 s for one level, 10 s for a batch, `0` silences
  - `--quiet`, `-v`, `--no-record`

  Results are recorded by default. `--max-states`, `--max-seconds` and `--record`
  are still accepted, so the commands written in earlier entries keep working.
- **Memory guard** (`src/memory.rs`): a port of ffwg's `MemoryGuard` for one
  search at a time. Each reading takes RAM available (standby list included),
  total RAM and commit headroom from `GlobalMemoryStatusEx`, and private bytes
  and working set from `K32GetProcessMemoryInfo`. On Linux it reads `/proc`
  instead. A reading is reused for 200 ms.

  | | `auto` (PC in use) | `max` (PC left to the solver) | `GB` |
  |---|---|---|---|
  | budget (private bytes) | held at start + 3/4 of free RAM | none | the number given |
  | floor of free RAM / commit | max(4 GB, 15 % RAM), at most 1/4 of free | max(1 GB, 3 % RAM) | as `max` |
  | stops on paging | no | yes | yes |

  Paging uses ffwg's test: in two fresh readings in a row, private bytes are
  ahead of the working set by 0.5 GB (or 3 %) more than the smallest gap seen.
  `--memory off` brings back the 50M state default.
- **Store in blocks.** Records, each a key plus a 4-byte parent and a 1-byte
  move, are kept in 64 MB blocks instead of three growing `Vec`s. Growth comes
  in 64 MB steps, never as a doubling copy of a multi-GB array. The hash table
  still doubles. Before any growth, the BFS asks the guard with a fresh reading
  (`can_grow`). If the growth would break a limit, the search stops with
  `memory limit reached (no room for X GB)`.

  hashbrown cannot run on past a refused doubling the way ffwg's own table does,
  so up to the size of the hash table can stay unused at the end.
- **Progress line**, every N seconds:

  ```
       10s  depth 55  layer            0 of 1,064,099     stored    13,835,173    1265k/s      360 MB  free 15.1 GB
  ```

  The columns are:
  - elapsed time;
  - BFS depth and position in the layer (greedy: expanded and open);
  - states stored;
  - expansions per second;
  - the search's own memory;
  - free RAM.

  The result line gains the search's memory in MB.
- Each run starts with one line of its limits, e.g. `memory auto: budget 11.5 GB,
  floor 3.8 GB (free now 15.3 GB); states no limit; time no limit; 12 threads`.

## Tests

- `tests/memory.rs`, with a fake memory reading:
  - auto's budget and floor;
  - stops on budget, free RAM and paging (two readings needed);
  - reuse of a reading;
  - `can_grow`, and `parse`;
  - BFS stops on memory, and on refused store growth, with nothing proven;
  - state and time limits stop both searches.
- `tests/bfs_baseline.rs`: the counts must not depend on the block size (Double07
  with 512-byte blocks).
- The BFS baseline is unchanged. Adv_Food_Boxes still takes 23 s (22.8 s before),
  with the same 39,242,026 states.

## Measured

The blocks also cut the memory per state, because nothing is lost to the spare
capacity of doubled arrays. On HoriHangerStack_hard (star4) it went from 41.8 to
27.8 B/state.

| run of star4 | end | states | time | memory |
|---|---|---|---|---|
| before: `--max-states 150000000` | state limit at depth 39 | 150.0M | 85 s | 41.8 B/state |
| now: default (`auto`: budget 11.5 GB, free 15.3 GB) | **solved, 40 moves, proven** | 157.4M | 75 s | 4.2 GB |

## Open

- A batch (`--all`) runs its levels one after another, with BFS threads inside
  each level. ffwg runs several levels at once with a shared budget; here one BFS
  already uses all cores.
- Running on past a refused hash-table doubling would need a table of our own.
