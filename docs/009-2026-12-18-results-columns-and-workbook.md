# 009: results.csv gets best, our and bound; results.xlsx

2026-12-18

## Why

`results.csv` had one length column, `best`, and it held only our own shortest
solution. Since docs/008 a shorter or unproven solution can come from elsewhere
(Raiter's archive). A stopped BFS also recorded no figure for how far it had
got. The Fish Fillets solver (`c:\git\ffwg\solver`) records both: `best` next
to `our`, and a lower `bound`. It also writes an Excel view of the record
(its docs/048). This entry adopts both.

## Columns

```
level;world;snakes;fruits;boxes;portals;best;bestSource;our;proven;bound;
bfsStates;bfsSeconds;status;recorded
```

- **`best`, `bestSource`**: the shortest known solution from any source, and who
  holds it: `ours`, `breadbox`, or `ours = breadbox` when the lengths are equal.
  Reference sets are listed in `results::REFERENCES` (folder under `solutions/`).
  The columns are derived: every save recomputes them from `our` and the
  reference files.
- **`our`**: our shortest. This was `best` before. `proven` is unchanged.
- **`bound`**: how far BFS got. No solution has fewer moves. A BFS that stops
  while expanding layer `d` has expanded every earlier layer without a win, so
  `bound = d + 1`. A proven level has `bound = our`. A later run that gets less
  far does not lower the bound. Its `bfsStates`/`bfsSeconds` are kept only if it
  raised the bound. A stopped BFS now writes its depth into `status`.
- Reference solutions never count towards `our`, `proven` or `bound` (CLAUDE.md).

`read` matches columns by header name. A file with the old header still reads,
and its `best` becomes `our`. `sbsolve results` rewrote the record in the new
format.

## results.xlsx

`write` saves `results.csv`, `results.md` and `docs/results.xlsx` together, so
every `solve` that records a result (a new solution, an improvement, a higher
bound) refreshes the workbook. So does `sbsolve results`. The writer
(`src/sheet.rs`) is trimmed from ffwg's `sheet_writer.rs`. It has typed cells, a
frozen bold header, an AutoFilter, fitted widths and fixed zip timestamps (the
same table gives the same bytes). It uses deflate from `miniz_oxide`, the one new
dependency, which ffwg uses too.

The sheet has the CSV's columns plus the in-game number (`no`) and
`bound %` = bound / best, where 100 % means the best known length is proven
minimal. `our` is green where it is as short as `best`, and `proven` is green
where BFS proved it. If the file is open in Excel, writing it is only a warning;
the CSV is already saved.

Checked: Excel opens the workbook (53 rows, percent and date
formats). Tests: `record_columns_are_consistent` (best ≤ our, bound ≤ best,
proven ⇒ bound = our), `the_workbook_opens_and_lists_every_level`, and unit tests
of the best/source derivation and the line format.

`tools/render_level_map.py` reads `our` now. An unsolved level shows the best
known length.

## Open

- Done the same day: the four levels then unsolved were run again. ★3 is proven
  at 63; 29, ★1 and ★6 have bounds 44, 39 and 44 (docs/008 §3).
