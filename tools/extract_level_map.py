"""Extract the level map (LevelSelector scene) of Snakebird.

Usage:  python -I tools/extract_level_map.py [<Snakebird_Data dir> [<out.json>]]

Needs an installed copy of the game. Defaults: Steam's default install folder, and
levels/map.json in this repository.

The map is a grid: every LevelNode is a child of the LevelGrid object at an
integer local position. Completing a level unlocks the nodes next to it
(LevelNode.DoUnlocks: the four orthogonal neighbours) unless a neighbour is a
"special unlock" node; Tutorial is unlocked from the start (m_DefaultUnlocked);
the final level unlocks once every level in LevelGrid.m_FinalRequiresCompleted
is done (LevelGrid.Start).
"""
import json, os, struct, sys

# Steam's default install folder; pass another one as the first argument.
DEFAULT_GAME = r"C:\Program Files (x86)\Steam\steamapps\common\Snakebird\Snakebird_Data"
GAME = sys.argv[1] if len(sys.argv) > 1 else DEFAULT_GAME
if not os.path.isfile(os.path.join(GAME, "mainData")):
    sys.exit(f"No Snakebird game data in {GAME}\n"
             "Install Snakebird from Steam, or pass the path of its Snakebird_Data folder.")
OUT = sys.argv[2] if len(sys.argv) > 2 else os.path.join(os.path.dirname(__file__), "..", "levels", "map.json")

import UnityPy



def mb_fields(raw):
    p = 8 + 4 + 8
    n = struct.unpack_from("<i", raw, p)[0]
    return raw[(p + 4 + n + 3) & ~3:]


def read_str(b, p):
    n = struct.unpack_from("<i", b, p)[0]
    return b[p + 4:p + 4 + n].decode(), (p + 4 + n + 3) & ~3


def scene_file(name):
    env = UnityPy.load(os.path.join(GAME, "mainData"))
    for o in env.objects:
        if o.type.name == "BuildSettings":
            levels = [os.path.splitext(os.path.basename(s))[0] for s in o.read().levels]
            return f"level{levels.index(name) - 1}"


env = UnityPy.load(os.path.join(GAME, scene_file("LevelSelector")))
tr_of_go = {}
for o in env.objects:
    if o.type.name == "Transform":
        t = o.read()
        tr_of_go[t.m_GameObject.path_id] = t

nodes, final = [], {}
for o in env.objects:
    if o.type.name != "MonoBehaviour":
        continue
    d = o.read(check_read=False)
    try:
        cls = d.m_Script.read().m_ClassName
    except Exception:
        continue
    b = mb_fields(o.get_raw_data())
    if cls == "LevelNode":
        level, p = read_str(b, 0)
        number = struct.unpack_from("<i", b, p)[0]
        p += 4 + 6 * 8  # six GameObject PPtrs
        default_unlocked, special_unlock = b[p] != 0, b[p + 4] != 0
        pos = tr_of_go[d.m_GameObject.path_id].m_LocalPosition
        nodes.append({"level": level, "number": number, "x": round(pos.x), "y": round(pos.y),
                      "defaultUnlocked": default_unlocked, "specialUnlock": special_unlock})
    elif cls == "LevelGrid":
        p = 8  # m_Selector
        final_level, p = read_str(b, p)
        p += 8  # m_UnlockOffset, m_UnlockOffsetIncrease
        n = struct.unpack_from("<i", b, p)[0]; p += 4
        req = []
        for _ in range(n):
            s, p = read_str(b, p)
            req.append(s)
        final = {"level": final_level, "requires": req}

nodes.sort(key=lambda n: n["number"])
os.makedirs(os.path.dirname(os.path.abspath(OUT)), exist_ok=True)
with open(OUT, "w") as f:
    json.dump({"nodes": nodes, "final": final}, f, indent=1)
print(f"{len(nodes)} nodes; final {final.get('level')} requires {len(final.get('requires', []))} levels")
for n in nodes:
    print(n)
print(final)
