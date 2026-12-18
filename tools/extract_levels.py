"""Extract Snakebird level geometry from the installed Unity 4.6 game data.

Usage:  python -I tools/extract_levels.py [<Snakebird_Data dir> [<out dir>]]

Needs an installed copy of the game. Defaults: Steam's default install folder, and
levels/ in this repository. The output is the game's content: do not publish it.
Needs UnityPy (pip install --no-deps UnityPy; then lz4 brotli Pillow attrs tpk_ar).
Writes <out>/<SceneName>.json and <out>/index.json, prints an ASCII map per level.

Facts used (from the decompiled Assembly-CSharp.dll):
- file `levelN` holds build scene N+1 (BuildSettings in mainData; mainData is scene 0)
- every grid object is a direct child of the GameObject with GridLogic; its cell is
  round(transform.localPosition), its cells are cell + IOccupier.m_Shape
- a Snake's body is its child transforms; the child at (0,0) is the head and the rest are
  chained by adjacency (Snake.Setup)
- MonoBehaviour fields are serialized without type trees, in declaration order
"""
import json, os, struct, sys

# Steam's default install folder; pass another one as the first argument.
DEFAULT_GAME = r"C:\Program Files (x86)\Steam\steamapps\common\Snakebird\Snakebird_Data"
GAME = sys.argv[1] if len(sys.argv) > 1 else DEFAULT_GAME
if not os.path.isfile(os.path.join(GAME, "mainData")):
    sys.exit(f"No Snakebird game data in {GAME}\n"
             "Install Snakebird from Steam, or pass the path of its Snakebird_Data folder.")
OUT = sys.argv[2] if len(sys.argv) > 2 else os.path.join(os.path.dirname(__file__), "..", "levels")

import UnityPy

os.makedirs(OUT, exist_ok=True)


def read_lvlmapping(path):
    d = open(path, "rb").read()
    p, out = 4, []
    while p < len(d):
        n = d[p]; p += 1
        out.append(d[p:p + n].decode()); p += n
    return dict(zip(out[0::2], out[1::2]))


def scene_names():
    env = UnityPy.load(os.path.join(GAME, "mainData"))
    for o in env.objects:
        if o.type.name == "BuildSettings":
            return [os.path.splitext(os.path.basename(s))[0] for s in o.read().levels]


def level_numbers(scenes):
    """In-game level numbers: LevelNode.m_Level / m_Number in the LevelSelector scene."""
    fname = f"level{scenes.index('LevelSelector') - 1}"
    env = UnityPy.load(os.path.join(GAME, fname))
    out = {}
    for o in env.objects:
        if o.type.name != "MonoBehaviour":
            continue
        try:
            if o.read(check_read=False).m_Script.read().m_ClassName != "LevelNode":
                continue
        except Exception:
            continue
        b = mb_fields(o.get_raw_data())
        n = struct.unpack_from("<i", b, 0)[0]
        name = b[4:4 + n].decode()
        out[name] = struct.unpack_from("<i", b, (4 + n + 3) & ~3)[0]
    return out


def mb_fields(raw):
    """Bytes after the MonoBehaviour header (GO PPtr, enabled, script PPtr, name)."""
    p = 8 + 4 + 8
    n = struct.unpack_from("<i", raw, p)[0]
    p = (p + 4 + n + 3) & ~3
    return raw[p:]


def parse_occupier(raw):
    b = mb_fields(raw)
    pushable = b[0] != 0
    n = struct.unpack_from("<i", b, 4)[0]
    shape = [list(struct.unpack_from("<ii", b, 8 + 8 * i)) for i in range(n)]
    rigid = b[8 + 8 * n] != 0
    return pushable, shape, rigid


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


def extract(fname, scene):
    env = UnityPy.load(os.path.join(GAME, fname))
    by_pid = {o.path_id: o for o in env.objects}
    tr_of_go, comps_of_go = {}, {}
    for o in env.objects:
        if o.type.name == "Transform":
            t = o.read()
            tr_of_go[t.m_GameObject.path_id] = t
        elif o.type.name == "MonoBehaviour":
            d = o.read(check_read=False)
            try:
                cls = d.m_Script.read().m_ClassName
            except Exception:
                cls = None
            comps_of_go.setdefault(d.m_GameObject.path_id, []).append((cls, o))
    grid_go = next((g for g, cs in comps_of_go.items() if any(c == "GridLogic" for c, _ in cs)), None)
    if grid_go is None:
        return None
    gl_raw = next(o for c, o in comps_of_go[grid_go] if c == "GridLogic").get_raw_data()
    # GridLogic fields: m_Width, m_Height, m_DeathY, m_FoodSpawnDelay, m_FoodInitDelay
    width, height, death_y = struct.unpack_from("<fff", mb_fields(gl_raw), 0)

    objects, unknown = [], set()
    go_index = {}
    for ch in tr_of_go[grid_go].m_Children:
        t = ch.read()
        gid = t.m_GameObject.path_id
        name = by_pid[gid].read().m_Name
        x, y = rnd(t.m_LocalPosition.x), rnd(t.m_LocalPosition.y)
        cs = {c: o for c, o in comps_of_go.get(gid, [])}
        ob = {"name": name, "x": x, "y": y}
        occ = next((k for k in ("StaticOccupier", "DynamicOccupier", "StaticTransparentOccupier", "Spike") if k in cs), None)
        if occ:
            pushable, shape, rigid = parse_occupier(cs[occ].get_raw_data())
            ob["occupier"] = {"Spike": "Static"}.get(occ, occ.replace("Occupier", ""))
            ob["pushable"] = pushable
            ob["shape"] = shape
        if "Snake" in cs:
            parts = [[rnd(c.read().m_LocalPosition.x), rnd(c.read().m_LocalPosition.y)] for c in t.m_Children]
            ob["kind"] = "snake"
            ob["shape"] = snake_body(parts)
        elif "Food" in cs:
            ob["kind"] = "fruit"
        elif "Spike" in cs:
            ob["kind"] = "spike"
        elif "WormGoal" in cs:
            ob["kind"] = "goal"
        elif "Portal" in cs:
            ob["kind"] = "portal"
            b = mb_fields(cs["Portal"].get_raw_data())
            ob["_endpoint_go"] = struct.unpack_from("<i", b, 4)[0]
        elif occ == "DynamicOccupier":
            ob["kind"] = "box"
        elif occ == "StaticOccupier":
            ob["kind"] = "wall"
        elif occ == "StaticTransparentOccupier":
            ob["kind"] = "transparent"
        else:
            ob["kind"] = "decor"
        extra = set(cs) - {"StaticOccupier", "DynamicOccupier", "StaticTransparentOccupier", "Spike", "Snake",
                           "Food", "WormGoal", "Portal", "PrefabSource", "TransformSaver", "PointOfInterest",
                           "DebugObject", "BoxLogic", "Goal2UV", None}
        if extra:
            ob["components"] = sorted(extra)
            unknown |= extra
        go_index[gid] = len(objects)
        objects.append(ob)
    for ob in objects:
        if "_endpoint_go" in ob:
            ob["endpoint"] = go_index.get(ob.pop("_endpoint_go"))
    return {"scene": scene, "file": fname, "width": rnd(width), "height": rnd(height),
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


worlds = read_lvlmapping(os.path.join(GAME, "StreamingAssets", "lvlmapping.bin"))
scenes = scene_names()
numbers = level_numbers(scenes)
index = []
for i in range(1, len(scenes)):
    fname = f"level{i - 1}"
    if not os.path.exists(os.path.join(GAME, fname)):
        continue
    lv = extract(fname, scenes[i])
    if lv is None:
        continue
    lv["world"] = worlds.get(scenes[i])
    lv["number"] = numbers.get(scenes[i])
    lv["ascii"] = ascii_map(lv)
    with open(os.path.join(OUT, scenes[i] + ".json"), "w") as f:
        json.dump(lv, f, indent=1)
    kinds = {}
    for ob in lv["objects"]:
        kinds[ob["kind"]] = kinds.get(ob["kind"], 0) + 1
    index.append({"scene": scenes[i], "number": lv["number"], "file": fname, "world": lv["world"],
                  "counts": kinds, "unknown_components": lv["unknown_components"]})
    print(f"== {scenes[i]} ({fname}, {lv['world']}) {lv['width']}x{lv['height']} deathY={lv['deathY']} {kinds}"
          + (f" UNKNOWN {lv['unknown_components']}" if lv["unknown_components"] else ""))
    print("\n".join(lv["ascii"]))
# Game order: by the number on the level map.
index.sort(key=lambda e: (e["number"] is None, e["number"] or 0))
with open(os.path.join(OUT, "index.json"), "w") as f:
    json.dump(index, f, indent=1)
