# Solutions

- [snakebird/](snakebird/): Snakebird, 53 levels
- [primer/](primer/): Snakebird Primer, 76 levels

One file per level, named by the level's number in the game: `20_...txt` is level 20,
`star1_...txt` is ★1 and `final_...txt` is the final level. The rest of the name is the
level's internal name in the game's files.

```
Level: 20 (50)
🟩 🠊  🟦 🠊 🠊 🠉  🟩 🠊 🠊 ...
```

- The first line says the level and the number of moves.
- 🟥 🟩 🟦 🟨 switch to the red, green, blue or yellow snakebird. Switching is not a move.
- 🠈 🠉 🠊 🠋 each move that snakebird by one step. If a line starts with an arrow, carry on
  with the same snakebird. Levels with one snakebird have no squares.
- The last line gives the internal name and says whether the solution is proven to be the
  shortest possible.

The format is that of Brian Raiter's
[Snakebird Shortest Solution Archive](https://www.muppetlabs.com/~breadbox/snakeboard/).
His solutions for Snakebird are in [snakebird/breadbox/](snakebird/breadbox/), for comparison.

If you see empty boxes instead of arrows, your device has no font with them.
