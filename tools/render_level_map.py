"""Draw a game's level map with its unlock links and our results.

Usage:  python -I tools/render_level_map.py [snakebird|primer]      (default: both)

Reads map.json and index.json in levels/<game>/ (tools/extract_levels.py) and
docs/<game>/results.csv; writes level-map.svg and level-map.md to docs/<game>/.
"""
import csv, json, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TITLES = {"snakebird": "Snakebird", "primer": "Snakebird Primer"}

CELL_W, CELL_H, GAP = 168, 92, 26
COLORS = {
    "Island levels": "#7cc36b", "Winter levels": "#9fd3ee", "Ruin levels": "#c8a27a",
    "Ocean levels": "#5d9be0", "Temple levels": "#e6c55a", "Space levels": "#a487d8",
    "Desert levels": "#e8955c", "Jungle levels": "#3f9e86", "Final level": "#e2685f",
}
NOTES = {
    "snakebird": """- In the game's data the star levels are numbers 57-62 and the final level is 52.
- Every scene called `WIP_...` or `Wip_...` is a real, numbered node on this map. The prefix is only
  the developers' working name ("work in progress") and was never renamed.
""",
    "primer": "",
}


def render(game):
    levels, docs = ROOT / "levels" / game, ROOT / "docs" / game
    m = json.loads((levels / "map.json").read_text(encoding="utf-8"))
    worlds = {e["scene"]: e["world"] for e in json.loads((levels / "index.json").read_text(encoding="utf-8"))}
    results = {r["level"]: r for r in csv.DictReader(open(docs / "results.csv", encoding="utf-8"), delimiter=";")}
    nodes = m["nodes"]
    at = {(n["x"], n["y"]): n for n in nodes}
    final = m["final"]
    start = next(n for n in nodes if n["defaultUnlocked"])
    xs = [n["x"] for n in nodes]; ys = [n["y"] for n in nodes]
    x0, x1, y0, y1 = min(xs), max(xs), min(ys), max(ys)


    def label(n):
        return n["label"]


    def box(n):
        col = n["x"] - x0
        row = y1 - n["y"]
        return 20 + col * (CELL_W + GAP), 70 + row * (CELL_H + GAP)


    def status(level):
        r = results.get(level, {})
        if r.get("our") and r.get("proven") == "yes":
            return f"{r['our']} moves, shortest", "#1b6e2a"
        if r.get("our"):
            return f"{r['our']} moves, not proven", "#8a5a00"
        if r.get("best"):
            return f"unsolved (known: {r['best']})", "#a01010"
        return "unsolved", "#a01010"


    W = 40 + (x1 - x0 + 1) * (CELL_W + GAP)
    H = 160 + (y1 - y0 + 1) * (CELL_H + GAP)
    svg = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" font-family="Segoe UI, Arial, sans-serif">',
           f'<rect width="{W}" height="{H}" fill="#fbfaf7"/>',
           f'<text x="20" y="32" font-size="20" font-weight="600">{TITLES[game]} level map: what unlocks what</text>',
           '<text x="20" y="54" font-size="13" fill="#444">Finishing a level unlocks the levels next to it (grey links). '
           f'{start["level"]} is open from the start. The final level (dashed) opens once all six star levels are done.</text>']
    # Unlock links between orthogonal neighbours (both directions; none into a special-unlock node).
    for n in nodes:
        for dx, dy in ((1, 0), (0, 1)):
            o = at.get((n["x"] + dx, n["y"] + dy))
            if not o or n["specialUnlock"] or o["specialUnlock"]:
                continue
            ax, ay = box(n); bx, by = box(o)
            svg.append(f'<line x1="{ax + CELL_W / 2}" y1="{ay + CELL_H / 2}" x2="{bx + CELL_W / 2}" y2="{by + CELL_H / 2}" '
                       'stroke="#9a9a9a" stroke-width="6" stroke-linecap="round"/>')
    # Final-level requirements.
    fn = next(n for n in nodes if n["level"] == final["level"])
    fx, fy = box(fn)
    for req in final["requires"]:
        r = next(n for n in nodes if n["level"] == req)
        rx, ry = box(r)
        svg.append(f'<line x1="{rx + CELL_W / 2}" y1="{ry + CELL_H / 2}" x2="{fx + CELL_W / 2}" y2="{fy + CELL_H / 2}" '
                   'stroke="#e2685f" stroke-width="2" stroke-dasharray="6 5" opacity="0.8"/>')
    for n in nodes:
        x, y = box(n)
        world = worlds.get(n["level"], "")
        fill = COLORS.get(world, "#dddddd")
        text, tcol = status(n["level"])
        stroke = "#222" if n["defaultUnlocked"] else ("#e2685f" if n["specialUnlock"] else "#555")
        svg.append(f'<rect x="{x}" y="{y}" width="{CELL_W}" height="{CELL_H}" rx="12" fill="{fill}" stroke="{stroke}" '
                   f'stroke-width="{3 if n["defaultUnlocked"] or n["specialUnlock"] else 1.5}"/>')
        svg.append(f'<text x="{x + 10}" y="{y + 26}" font-size="20" font-weight="700">{label(n)}</text>')
        svg.append(f'<text x="{x + 10}" y="{y + 48}" font-size="12">{n["level"]}</text>')
        svg.append(f'<text x="{x + 10}" y="{y + 66}" font-size="11" fill="#333">{world.replace(" levels", "")}</text>')
        svg.append(f'<text x="{x + 10}" y="{y + 83}" font-size="11" font-weight="600" fill="{tcol}">{text}</text>')
        if n["defaultUnlocked"]:
            svg.append(f'<text x="{x + CELL_W - 52}" y="{y + 26}" font-size="12" font-weight="700">START</text>')
    # Legend.
    lx, ly = 20, H - 40
    used = [(w, c) for w, c in COLORS.items() if w in worlds.values()]
    for i, (world, col) in enumerate(used):
        svg.append(f'<rect x="{lx + i * 150}" y="{ly}" width="18" height="18" rx="4" fill="{col}" stroke="#555"/>')
        svg.append(f'<text x="{lx + i * 150 + 24}" y="{ly + 14}" font-size="13">{world}</text>')
    svg.append("</svg>")
    (docs / "level-map.svg").write_text("\n".join(svg), encoding="utf-8", newline="\n")

    # Markdown: the same grid as a table, plus the rules.
    rows = []
    for y in range(y1, y0 - 1, -1):
        cells = []
        for x in range(x0, x1 + 1):
            n = at.get((x, y))
            if not n:
                cells.append("")
                continue
            cells.append(f'**{label(n)}** {n["level"]}')
        rows.append("| " + " | ".join(cells) + " |")
    stars = sorted((n for n in nodes if n["level"] in final["requires"]), key=label)
    md = f"""# {TITLES[game]}: level map and unlock order

Generated by `tools/render_level_map.py` from the game's `LevelSelector` scene
(`tools/extract_levels.py`) and `results.csv`. Do not edit by hand.

![level map](level-map.svg)

## How levels unlock (from the game's code)

- The map is a grid. Every level node sits on an integer cell (`LevelNode` under `LevelGrid`).
- **{start["level"]} ({label(start)})** is unlocked from the start (`m_DefaultUnlocked`).
- **Finishing a level unlocks its four neighbours** on the grid (left, right, up, down), whatever
  their number (`LevelNode.DoUnlocks`). Numbers only label the levels; they do not order them.
  The order you play in is any path through the grid from {start["level"]}.
- **The final level (`{final["level"]}`)** is a special-unlock node: no neighbour opens
  it. It opens once all of these are finished (`LevelGrid.m_FinalRequiresCompleted`):
  {", ".join(f"{label(n)} `{n['level']}`" for n in stars)}. These are the six star levels at the
  edges of the map, which are themselves unlocked by their neighbours like any other level.
{NOTES[game]}
## The grid

Rows are map rows (top = up), columns go left to right; ★ = required for the final level.

| {" | ".join(f"x={x}" for x in range(x0, x1 + 1))} |
|{"---|" * (x1 - x0 + 1)}
""" + "\n".join(rows) + "\n"
    (docs / "level-map.md").write_text(md, encoding="utf-8", newline="\n")
    print(f"wrote docs/{game}/level-map.svg and level-map.md")


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    for game in sys.argv[1:] or TITLES:
        render(game)
