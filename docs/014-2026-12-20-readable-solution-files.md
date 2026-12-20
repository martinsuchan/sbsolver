# 014: Solution files that people can read

2026-12-20

The files in `solutions/` were named by scene and held strings like `1R2RRU1RRRR`. A
player could not tell which level a file was for, nor which snake was number 1. Both now
follow Raiter's archive (docs/008).

## What changed

- **Names start with the number in the game**: `20_Food06_hard_double.txt`,
  `star1_WIP_Hook_hard.txt` (★1 = our number 57), `final_FinalLevel.txt` (52). Numbers have
  two digits so that the files sort. `results::solution_path` builds the name.
- **The results and the level map use the same labels**: ★1-★6 and Final instead of 57-62
  and 52. `results.csv` has a new first column `no`; in the workbook the labels are text in
  a column of numbers. Older docs entries keep the numbers of the game's data.
- **The content is the archive's format**: `Level: 20 (50)`, then arrows (U+1F808-1F80B)
  with a coloured square where the snake changes. Comments (`#`) with the scene name and
  the proof follow the moves. `moves::format_arrows` writes it. A run of one snake's moves
  stays on one line if it fits.
- **The command line takes both notations.** `play` and `verify --moves` also accept the
  arrows. `solve` still prints the short letters.
- `tools/import_breadbox.py` copies the archive's text as it is and adds its source.
- `solutions/README.md` explains the format to players.

## The colours

docs/008 said that the archive's colours do not follow the game's snakes. That was wrong:
it compared them with our snake numbers, which are only the order in the level file. By
snake name they agree in all 34 levels with more than one snake: `Snake01` is red,
`Snake02` green, `Snake03` blue (`Level::colour`). So a square needs no key in the file.
`show` now names the colours, and the maps of `show` and `play` use R, G and B for them;
before, the letters followed the snake numbers.

## Checks

- All 106 converted files have the same moves by the same snakes as before.
- `tests/levels.rs` replays every file, checks its name and length, and checks that ours
  are exactly what `sbsolve solve` would write.

## Open

- The arrows need a font that has them. Windows does (Segoe UI Symbol). Other systems were
  not tried.
