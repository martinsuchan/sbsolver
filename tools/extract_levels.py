"""Extract the levels and the level map of Snakebird or Snakebird Primer from the installed game.

Usage:  python -I tools/extract_levels.py snakebird|primer [--data <..._Data dir>] [--out <dir>]

Needs an installed copy of the game (Steam's default folder, or --data). The output is the
game's content: do not publish it. Default output: levels/<game>/ in this repository, which
git ignores. Writes there
- <Scene>.json per level, and prints an ASCII map of each,
- index.json: the levels in game order with their labels,
- map.json: the level map (docs/005). Completing a level unlocks the four neighbours of its
  node, unless a neighbour is a "special unlock" node; the final level unlocks once every
  level in `final.requires` is done (LevelNode.DoUnlocks, LevelGrid.Start).

Facts used (from the decompiled Assembly-CSharp.dll; the same in both games, docs/015):
- every grid object is a direct child of the GameObject with GridLogic; its cell is
  round(transform.localPosition), its cells are cell + IOccupier.m_Shape
- a Snake's body is its child transforms; the child at (0,0) is the head and the rest are
  chained by adjacency (Snake.Setup)
"""
import json, os, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # python -I leaves it out
import unity_data

# Components that are only looks or bookkeeping. Anything else on a grid object is reported.
COSMETIC = {"PrefabSource", "TransformSaver", "PointOfInterest", "DebugObject", "BoxLogic", "Goal2UV", None}
OCCUPIERS = ("StaticOccupier", "DynamicOccupier", "StaticTransparentOccupier", "Spike")
KNOWN = set(OCCUPIERS) | {"Snake", "Food", "WormGoal", "Portal"} | COSMETIC


def parse_occupier(f):
    pushable = f.flag()
    shape = [[f.i32(), f.i32()] for _ in range(f.i32())]
    return pushable, shape


def rnd(v):
    return int(round(v))


def snake_body(parts):
    """Snake.Setup: head = part at (0,0), then greedy adjacency chain."""
    lst = list(parts)
    h = lst.index([0, 0])
    lst[h], lst[0] = lst[0], [0, 0]
    for j in range(1, len(lst)):
        prev = lst[j - 1]
        for k in range(j, len(lst)):
            if abs(prev[0] - lst[k][0]) + abs(prev[1] - lst[k][1]) == 1:
                lst[j], lst[k] = lst[k], lst[j]
                break
    return lst


def extract(game, fname, name):
    scene = unity_data.Scene(game, fname)
    grid = scene.of_class("GridLogic")
    if not grid:
        return None
    (grid_go, f), = grid
    width, height, death_y = f.f32(), f.f32(), f.f32()  # m_Width, m_Height, m_DeathY

    objects, unknown = [], set()
    go_index = {}
    for ch in scene.transform[grid_go].m_Children:
        t = ch.read()
        gid = t.m_GameObject.path_id
        x, y = rnd(t.m_LocalPosition.x), rnd(t.m_LocalPosition.y)
        cs = {c: o for c, o in scene.scripts.get(gid, [])}
        ob = {"name": scene.by_id[gid].read().m_Name, "x": x, "y": y}
        occ = next((k for k in OCCUPIERS if k in cs), None)
        if occ:
            pushable, shape = parse_occupier(scene.fields(cs[occ]))
            ob["occupier"] = {"Spike": "Static"}.get(occ, occ.replace("Occupier", ""))
            ob["pushable"] = pushable
            ob["shape"] = shape
        if "Snake" in cs:
            parts = [c.read().m_LocalPosition for c in t.m_Children]
            ob["kind"] = "snake"
            ob["shape"] = snake_body([[rnd(p.x), rnd(p.y)] for p in parts])
        elif "Food" in cs:
            ob["kind"] = "fruit"
        elif "Spike" in cs:
            ob["kind"] = "spike"
        elif "WormGoal" in cs:
            ob["kind"] = "goal"
        elif "Portal" in cs:
            ob["kind"] = "portal"
            ob["_endpoint_go"] = scene.fields(cs["Portal"]).ref()  # m_EndPoint
        elif occ == "DynamicOccupier":
            ob["kind"] = "box"
        elif occ == "StaticOccupier":
            ob["kind"] = "wall"
        elif occ == "StaticTransparentOccupier":
            ob["kind"] = "transparent"
        else:
            ob["kind"] = "decor"
        extra = set(cs) - KNOWN
        if extra:
            ob["components"] = sorted(extra)
            unknown |= extra
        go_index[gid] = len(objects)
        objects.append(ob)
    for ob in objects:
        if "_endpoint_go" in ob:
            ob["endpoint"] = go_index.get(ob.pop("_endpoint_go"))
    return {"scene": name, "file": fname, "width": rnd(width), "height": rnd(height),
            "deathY": death_y, "objects": objects, "unknown_components": sorted(unknown)}


GLYPH = {"wall": "#", "spike": "^", "fruit": "o", "goal": "@", "portal": "O", "transparent": "~", "decor": "?"}
SNAKE = "RGBYP"
BOX = "abcdefgh"


def ascii_map(lv):
    cells = {}
    si = bi = 0
    for ob in lv["objects"]:
        k = ob["kind"]
        shape = ob.get("shape") or [[0, 0]]
        if k == "snake":
            for i, (dx, dy) in enumerate(shape):
                cells[(ob["x"] + dx, ob["y"] + dy)] = SNAKE[si % 5] if i == 0 else SNAKE[si % 5].lower()
            si += 1
            continue
        g = BOX[bi % 8] if k == "box" else GLYPH.get(k, "?")
        if k == "box":
            bi += 1
        for dx, dy in shape:
            cells[(ob["x"] + dx, ob["y"] + dy)] = g
    if not cells:
        return []
    xs = [c[0] for c in cells]; ys = [c[1] for c in cells]
    x0, x1 = min(0, min(xs)), max(lv["width"] - 1, max(xs))
    y0, y1 = min(0, min(ys)), max(lv["height"] - 1, max(ys))
    return ["".join(cells.get((x, y), ".") for x in range(x0, x1 + 1)) for y in range(y1, y0 - 1, -1)]


def main():
    game, out = unity_data.arguments(__doc__.splitlines()[0], "output folder (default levels/<game>)")
    out = out or os.path.join(unity_data.ROOT, "levels", game.key)
    os.makedirs(out, exist_ok=True)
    sys.stdout.reconfigure(encoding="utf-8")
    worlds = game.worlds()
    nodes, final = game.level_map()
    files = {}
    for fname, name in game.scenes:
        files.setdefault(name, fname)

    def write(name, data):
        with open(os.path.join(out, name + ".json"), "w", encoding="utf-8") as f:
            json.dump(data, f, indent=1)

    index = []
    for node in nodes:  # in game order
        name = node["level"]
        lv = extract(game, files[name], name)
        lv["world"] = worlds.get(name)
        lv["ascii"] = ascii_map(lv)
        write(name, lv)
        kinds = {}
        for ob in lv["objects"]:
            kinds[ob["kind"]] = kinds.get(ob["kind"], 0) + 1
        index.append({"scene": name, "number": node["number"], "label": node["label"], "prefix": node["prefix"],
                      "file": lv["file"], "world": lv["world"], "counts": kinds,
                      "unknown_components": lv["unknown_components"]})
        print(f"== {node['label']} {name} ({lv['file']}, {lv['world']}) {lv['width']}x{lv['height']} deathY={lv['deathY']} {kinds}"
              + (f" UNKNOWN {lv['unknown_components']}" if lv["unknown_components"] else ""))
        print("\n".join(lv["ascii"]))
    write("index", index)
    write("map", {"nodes": nodes, "final": final})
    print(f"{len(index)} levels of {game.title} written to {out}")


if __name__ == "__main__":
    main()
