# 011: Game data stays out of the repository

2026-12-18

The project moved to a public GitHub repository. The levels are Noumenon Games'
work, so they are not published with it.

- `levels/` is in `.gitignore`. Everyone extracts it from their own installed copy
  of the game (README, *Getting the levels*). Both extraction scripts now default
  to Steam's install folder and to `levels/`, and say what to do if the game is
  not found.
- `tests-data/saves/` is ignored too. A recorded save is easy to make again
  (docs/002, *Adding oracle fixtures*).
- Without levels, `sbsolve` stops with a message that says how to get them. This
  also keeps `sbsolve results` from rewriting the record without level numbers.
- Tests that need the levels or a save are skipped when those are missing. The
  memory-limit tests now use a small level of their own.
- `solutions/breadbox/` stays, credited to Brian Raiter in the README and in every
  file.

Other solvers: apocalyptech's and Snellman's repositories include transcribed maps
of all levels. Raiter's sbird ships only the levels of the free demo.
