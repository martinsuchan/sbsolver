# 004 — Allocation-free state and parallel BFS

2026-12-18

The first full BFS run (docs/003) expanded only about 150 thousand states per
second on one thread. Adv_Food_Boxes needed 39 M states and 255 s, and two box
levels hit the 40 M limit. This step makes the same search about 11× faster
without changing a single node count.

---

## 1. `State` is a fixed-size `Copy` value

Before, `State` held `Vec<Vec<Cell>>` for the snakes plus three more vectors. A
step cloned all of them, and the simulation allocated a dozen small vectors per
step for push sets, old and new cells, and gravity bookkeeping.

Now:

- `Body` is `[Cell; 32]` plus a length. It derefs to the occupied slice, and its
  `Eq`/`Hash` look only at that slice.
- `State` holds `[Body; 4]`, `[Option<Cell>; 8]` for boxes, the fruit mask and
  `[u8; 4]` for the portal receivers, plus the counts. It is about 300 bytes and
  is copied with a memcpy.
- Limits checked when a `Sim` is created: at most 4 snakes, 8 boxes and 4
  portals, and snakes at most 32 long including all fruit. The corpus maximum is
  3 snakes, 4 boxes, 2 portals and 29 cells (Food04_hard: 3 + 26 fruit).
- Inside `Sim`:
  - push sets and gravity sets are `u32` object masks;
  - the support graph is a reused list of (object, standing-on) pairs;
  - cell lists go through three reused buffers.
- Fields are private behind accessors (`snakes()`, `boxes()`, `recv()`, and
  their `_mut` forms) so the unused tail of each array never leaks out.

## 2. Parallel BFS with a serial insertion order

Each BFS layer is processed in batches of `threads × 8` chunks of 1024 states:

- Worker threads (`std::thread::scope`, chunks taken from an atomic counter)
  decode, expand and encode. Each drops any successor already in the store: the
  store is read-only during a batch. A chunk stops at its first winning move.
- The main thread then inserts the remaining successors **in chunk order**,
  skipping duplicates. On a win, it inserts the entries before it and returns.

As a result the store grows in exactly the same order as in the serial search,
for any thread count. Node indices, state counts and the solution chosen among
equal-length ones are all reproducible.

`--threads N` sets the count; by default it is the machine's parallelism. Greedy
stays serial.

## 3. Regression baseline

`tests-data/bfs-baseline.csv` pins the BFS state count and solution length of 14
levels that each need under 2 M states. They were recorded with the original
serial, allocating version. `tests/bfs_baseline.rs` runs each with 1 and with 4
threads, and both must match exactly. After the refactor they do, so the new
physics is identical to the old on every state those searches touch.
Accept a deliberate change with `UPDATE_BASELINE=1` and review the CSV diff (the
same workflow as in ffwg).

## 4. Measured

On a 12-core ARM64 machine:

| Level | States | Before | After |
|---|--:|--:|--:|
| Adv_Food_Boxes | 39,242,026 | 254.9 s | 22.8 s |

The memory cost is unchanged, at about 30–42 bytes per state (key, parent,
move, hash table).

## Open

- The main thread's insertion is serial. It is the next bottleneck once worker
  throughput grows further: pipelining insertion with expansion, or a sharded
  table, would remove it.
- Memory, not time, will bound the biggest levels: ~6 GB for 150 M states.
  Options are a compact parent encoding, storing only the frontier and keeping
  visited states as a hash set of fingerprints, or a bidirectional search.
