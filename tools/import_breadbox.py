"""Import Brian Raiter's Snakebird shortest-solution archive as reference solutions.

The archive (https://www.muppetlabs.com/~breadbox/snakeboard/) has one file per
level: a header "Level: <label> (<moves>)" and a stream of arrows, with a coloured
square wherever the active snakebird changes. Its colours do not follow the
game's snake colours, so for each level this tries every assignment of colours to
our snake numbers and keeps the one that replays to a win in our simulator
(`sbsolve verify --moves`). Exactly one assignment must win.

Writes solutions/breadbox/<Scene>.txt and prints a summary table (docs/008).

Usage (download index.html and the level-*.txt files into one folder first):

    python -I tools/import_breadbox.py <download-dir>

Then refresh the `best` column and the views: `sbsolve results` (docs/009).
"""

import itertools
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EXE = ROOT / "rust" / "target" / "release" / "sbsolve.exe"
OUT = ROOT / "solutions" / "breadbox"
URL = "https://www.muppetlabs.com/~breadbox/snakeboard/"

ARROWS = {"\U0001F808": "L", "\U0001F809": "U", "\U0001F80A": "R", "\U0001F80B": "D"}
COLOURS = {"\U0001F7E5": "red", "\U0001F7E6": "blue", "\U0001F7E9": "green"}


def level_number(label: str) -> int:
    """Archive file label -> our level number (docs/005: star K = 56 + K, final = 52)."""
    if label == "final":
        return 52
    if label.startswith("star"):
        return 56 + int(label[4:])
    return int(label)


def unproven_files(index_html: str) -> set[str]:
    """Files whose index row carries the bold '?' (shortest not known)."""
    rows = re.findall(r'<a href="(level-[^"]+)">\d+</a></td><td>(.*?)</td>', index_html)
    return {f for f, mark in rows if "?" in mark}


def snakes(scene: str) -> list[str]:
    out = subprocess.run([str(EXE), "show", scene], capture_output=True, text=True, check=True).stdout
    return re.findall(r"snake \d+ = (\S+)", out)


def verify(scene: str, moves: str) -> bool:
    r = subprocess.run([str(EXE), "verify", scene, "--moves", moves], capture_output=True, text=True)
    return r.returncode == 0


def main() -> None:
    src = Path(sys.argv[1])
    index = json.loads((ROOT / "levels" / "index.json").read_text(encoding="utf-8"))
    scene_of = {e["number"]: e["scene"] for e in index}
    unproven = unproven_files((src / "index.html").read_text(encoding="utf-8"))
    OUT.mkdir(parents=True, exist_ok=True)
    rows = []
    for path in sorted(src.glob("level-*.txt")):
        text = path.read_text(encoding="utf-8")
        head, body = text.split("\n", 1)
        m = re.match(r"Level: (.+) \((\d+)\)", head.strip())
        stated = int(m.group(2))
        label = path.stem[len("level-"):]
        num = level_number(label)
        scene = scene_of[num]
        names = snakes(scene)
        toks = body.split()
        bad = [t for t in toks if t not in ARROWS and t not in COLOURS]
        assert not bad, f"{path.name}: unknown glyphs {bad}"
        arrows = sum(t in ARROWS for t in toks)
        used = [c for c in COLOURS if c in toks]
        wins = []
        for perm in itertools.permutations(range(1, len(names) + 1), len(used)):
            colour_to = dict(zip(used, perm))
            moves = "".join(ARROWS.get(t) or str(colour_to[t]) for t in toks)
            if verify(scene, moves):
                wins.append((colour_to, moves))
        assert len(wins) == 1, f"{path.name} ({scene}): {len(wins)} colour assignments win"
        colour_to, moves = wins[0]
        proven = path.name not in unproven
        status = "proven minimal by the archive" if proven else "archive marks it not proven minimal (?)"
        colours = ", ".join(f"{COLOURS[c]} = {n}" for c, n in colour_to.items()) or "single snake"
        snake_list = ", ".join(f"{i + 1} = {n}" for i, n in enumerate(names))
        (OUT / f"{scene}.txt").write_text(
            f"# {scene}: {arrows} moves, Breadbox archive {URL}{path.name}, {status}\n"
            f"# snakes: {snake_list}\n"
            f"# archive colours: {colours}\n"
            f"{moves}\n",
            encoding="utf-8",
        )
        rows.append((num, scene, stated, arrows, proven))
    print("| No. | Level | Archive | Arrows | Archive proven |")
    print("|--:|---|--:|--:|:-:|")
    for num, scene, stated, arrows, proven in sorted(rows):
        print(f"| {num} | {scene} | {stated} | {arrows} | {'yes' if proven else 'no'} |")
    print(f"{len(rows)} levels imported to {OUT}")


if __name__ == "__main__":
    main()
