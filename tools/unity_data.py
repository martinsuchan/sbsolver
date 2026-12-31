"""What the extraction scripts share: where each game is, and how to read its Unity data.

Both games come from one code base, but were built with different Unity versions:

| | Snakebird | Snakebird Primer |
|---|---|---|
| Unity | 4.6.5 | 2018.2.20 |
| build settings | mainData, which is also scene 0 | globalgamemanagers |
| scene N is in | level{N-1} | level{N} |
| object reference (PPtr) | 4 + 4 bytes | 4 + 8 bytes |

MonoBehaviour fields are serialized without type trees, in declaration order, so the
scripts read them raw with `Fields`.

Needs UnityPy (pip install --no-deps UnityPy; the rest is in the README).
"""
import argparse, os, struct, sys

ROOT = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
STEAM = r"C:\Program Files (x86)\Steam\steamapps\common"

GAMES = {
    "snakebird": {"title": "Snakebird", "data": os.path.join(STEAM, "Snakebird", "Snakebird_Data"),
                  "settings": "mainData", "first_scene_file": 1, "long_ids": False},
    "primer": {"title": "Snakebird Primer", "data": os.path.join(STEAM, "Snakebird Primer", "SnakebirdPrimer_Data"),
               "settings": "globalgamemanagers", "first_scene_file": 0, "long_ids": True},
}


def arguments(description, out_help):
    """Command line of the extraction scripts: <game> [--data DIR] [--out PATH]."""
    p = argparse.ArgumentParser(description=description)
    p.add_argument("game", choices=GAMES)
    p.add_argument("--data", help="the game's ..._Data folder, if it is not in Steam's default place")
    p.add_argument("--out", help=out_help)
    a = p.parse_args()
    return Game(a.game, a.data), a.out


class Fields:
    """Reads serialized MonoBehaviour fields one after another."""

    def __init__(self, raw, long_ids):
        self.b, self.p, self.long_ids = raw, 0, long_ids
        self.ref(); self.flag(); self.ref(); self.string()  # GameObject, enabled, script, name

    def i32(self):
        v = struct.unpack_from("<i", self.b, self.p)[0]; self.p += 4
        return v

    def f32(self):
        v = struct.unpack_from("<f", self.b, self.p)[0]; self.p += 4
        return v

    def flag(self):
        v = self.b[self.p] != 0; self.p += 4
        return v

    def string(self):
        n = self.i32()
        v = self.b[self.p:self.p + n].decode(); self.p = (self.p + n + 3) & ~3
        return v

    def ref(self):
        """An object reference; its path id."""
        self.i32()
        if not self.long_ids:
            return self.i32()
        v = struct.unpack_from("<q", self.b, self.p)[0]; self.p += 8
        return v


class Scene:
    """One loaded scene: its transforms and scripts by GameObject."""

    def __init__(self, game, file):
        import UnityPy
        self.game = game
        env = UnityPy.load(os.path.join(game.data, file))
        self.by_id = {o.path_id: o for o in env.objects}
        self.transform, self.scripts = {}, {}
        for o in env.objects:
            if o.type.name == "Transform":
                t = o.read()
                self.transform[t.m_GameObject.path_id] = t
            elif o.type.name == "MonoBehaviour":
                d = o.read(check_read=False)
                try:
                    cls = d.m_Script.read().m_ClassName
                except Exception:
                    cls = None
                self.scripts.setdefault(d.m_GameObject.path_id, []).append((cls, o))

    def fields(self, obj):
        return Fields(obj.get_raw_data(), self.game.long_ids)

    def of_class(self, cls):
        """(GameObject id, fields) of every script of a class."""
        return [(g, self.fields(o)) for g, cs in self.scripts.items() for c, o in cs if c == cls]


class Game:
    def __init__(self, key, data=None):
        g = GAMES[key]
        self.key, self.title, self.long_ids = key, g["title"], g["long_ids"]
        self.data = data or g["data"]
        settings = os.path.join(self.data, g["settings"])
        if not os.path.isfile(settings):
            sys.exit(f"No {self.title} game data in {self.data}\n"
                     f"Install {self.title} from Steam, or pass the path of its _Data folder with --data.")
        try:
            import UnityPy
        except ImportError:
            sys.exit("UnityPy is missing, see README, \"Getting the levels\".")
        build = next(o for o in UnityPy.load(settings).objects if o.type.name == "BuildSettings").read()
        names = [os.path.splitext(os.path.basename(s))[0] for s in getattr(build, "scenes", None) or build.levels]
        first = g["first_scene_file"]
        # (file, scene name) in build order; Snakebird's scene 0 is mainData, which holds no level.
        self.scenes = [(f"level{i - first}", names[i]) for i in range(first, len(names))]

    def scene(self, name):
        return Scene(self, next(f for f, s in self.scenes if s == name))

    def worlds(self):
        """StreamingAssets/lvlmapping.bin: scene -> world (a count, then pairs of strings)."""
        d = open(os.path.join(self.data, "StreamingAssets", "lvlmapping.bin"), "rb").read()
        p, out = 4, []
        while p < len(d):
            n = d[p]; p += 1
            out.append(d[p:p + n].decode()); p += n
        return dict(zip(out[0::2], out[1::2]))

    def level_map(self):
        """The level map (LevelSelector scene): its nodes in game order, and the final level.

        `label` is what the game calls the level and `prefix` the same for file names:
        ("20", "20"), ("★1", "star1"), ("Final", "final"); docs/005, docs/015.
        """
        scene = self.scene("LevelSelector")
        (_, f), = scene.of_class("LevelGrid")
        f.ref()  # m_Selector
        final = f.string()
        if self.key == "primer":
            f.string()  # m_StartLevel
        f.f32(); f.f32()  # m_UnlockOffset, m_UnlockOffsetIncrease
        final = {"level": final, "requires": [f.string() for _ in range(f.i32())]}
        nodes = []
        for go, f in scene.of_class("LevelNode"):
            level = f.string()
            # Snakebird stores a number: 57-62 are the star levels, 52 the final one.
            # Primer stores the text shown on the map: "61", "*5", "Final".
            if self.key == "primer":
                text = f.string()
                star = int(text[1:]) if text.startswith("*") else None
                number = int(text) if text.isdigit() else None
            else:
                number = f.i32()
                star = number - 56 if level in final["requires"] else None
            if level == final["level"]:
                label, prefix, order = "Final", "final", (2, 0)
            elif star is not None:
                label, prefix, order = f"★{star}", f"star{star}", (1, star)
            else:
                label, prefix, order = str(number), f"{number:02}", (0, number)
            for _ in range(6):  # prefabs
                f.ref()
            pos = scene.transform[go].m_LocalPosition
            nodes.append((order, {"level": level, "number": number, "label": label, "prefix": prefix,
                                  "x": round(pos.x), "y": round(pos.y),
                                  "defaultUnlocked": f.flag(), "specialUnlock": f.flag()}))
        nodes.sort(key=lambda n: n[0])
        return [n for _, n in nodes], final
