"""Import Brian Raiter's Snakebird shortest-solution archive as reference solutions.

The archive (https://www.muppetlabs.com/~breadbox/snakeboard/) has one file per
level: a header "Level: <label> (<moves>)" and a stream of arrows, with a coloured
square wherever the active snakebird changes. Our solution files use the same format
(docs/014), so the text is copied as it is, with a comment that names its source.
Every solution must replay to a win in our simulator (`sbsolve verify --moves`).

Writes solutions/breadbox/<label>_<Scene>.txt and prints a summary table (docs/008).

Usage (download the index page as index.html and the level-*.txt files into one
folder first, and build sbsolve):

    python -I tools/import_breadbox.py <download-dir>

Then refresh the `best` column and the views: `sbsolve results` (docs/009).
"""

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EXE = ROOT / "rust" / "target" / "release" / "sbsolve.exe"
OUT = ROOT / "solutions" / "breadbox"
URL = "https://www.muppetlabs.com/~breadbox/snakeboard/"

ARROWS = "\U0001F808\U0001F809\U0001F80A\U0001F80B"
SQUARES = "\U0001F7E5\U0001F7E6\U0001F7E9"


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


def verify(scene: str, moves: str) -> bool:
    r = subprocess.run([str(EXE), "verify", scene, "--moves", moves], capture_output=True)
    return r.returncode == 0


def main() -> None:
    src = Path(sys.argv[1])
    index = json.loads((ROOT / "levels" / "index.json").read_text(encoding="utf-8"))
    scene_of = {e["number"]: e["scene"] for e in index}
    unproven = unproven_files((src / "index.html").read_text(encoding="utf-8"))
    OUT.mkdir(parents=True, exist_ok=True)
    rows = []
    for path in src.glob("level-*.txt"):
        lines = [line.rstrip() for line in path.read_text(encoding="utf-8").strip().splitlines()]
        stated = int(re.fullmatch(r"Level: .+ \((\d+)\)", lines[0]).group(1))
        label = path.stem[len("level-"):]
        num = level_number(label)
        scene = scene_of[num]
        body = "\n".join(lines[1:])
        bad = set(body) - set(ARROWS + SQUARES + " \n")
        assert not bad, f"{path.name}: unknown glyphs {bad}"
        arrows = sum(c in ARROWS for c in body)
        assert arrows == stated, f"{path.name}: states {stated} moves, has {arrows}"
        assert verify(scene, body), f"{path.name} ({scene}): does not replay to a win"
        proven = path.name not in unproven
        status = "proven minimal by the archive" if proven else "archive marks it not proven minimal (?)"
        # As results::solution_path names it: two digits, so that the files sort.
        prefix = label.zfill(2) if label.isdigit() else label
        (OUT / f"{prefix}_{scene}.txt").write_text(
            f"{lines[0]}\n{body}\n\n"
            f"# {scene}: {arrows} moves, {status}\n"
            f"# by Brian Raiter, {URL}{path.name}\n",
            encoding="utf-8",
            newline="\n",
        )
        rows.append((num, scene, arrows, proven))
    print("| No. | Level | Moves | Archive proven |")
    print("|--:|---|--:|:-:|")
    for num, scene, arrows, proven in sorted(rows):
        print(f"| {num} | {scene} | {arrows} | {'yes' if proven else 'no'} |")
    print(f"{len(rows)} levels imported to {OUT}")


if __name__ == "__main__":
    main()
