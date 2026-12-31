"""Decode the undo history Snakebird and Snakebird Primer keep in SavesDir/main.sav.

Usage:  python -I tools/decode_save.py <main.sav> [<out.json>]

When the game is quit in the middle of a level, GridLogic.OnApplicationQuit stores
every board state of that level (one per completed move, plus the start) in the
save. Each state lists the "transient" objects (those with an ISavesState
component: snakes, fruit, boxes) with their cell, and for snakes the body.

Output JSON: {"level": name, "step": current step, "states": [[{"name", "x", "y",
"body"?}, ...], ...]}. A snake's "body" is relative to its head, head first.
The solver test suite replays these: for every consecutive pair of states some
single move must turn the first into the second (tests/save_oracle.rs).
"""
import json, struct, sys


class R:
    def __init__(self, b):
        self.b, self.p = b, 0

    def take(self, n):
        v = self.b[self.p:self.p + n]; self.p += n
        return v

    def i32(self): return struct.unpack("<i", self.take(4))[0]
    def i16(self): return struct.unpack("<h", self.take(2))[0]
    def i64(self): return struct.unpack("<q", self.take(8))[0]
    def f32(self): return struct.unpack("<f", self.take(4))[0]

    def string(self):  # .NET BinaryWriter: 7-bit encoded length
        n = s = 0
        while True:
            c = self.take(1)[0]
            n |= (c & 0x7F) << s; s += 7
            if c < 0x80:
                break
        return self.take(n).decode("utf-8")


HASH = 16  # Murmur3.READ_SIZE
TRANSFORM = 40  # TransformSaver: position(3f) scale(3f) rotation(4f)


def decode_state(b):
    r = R(b)
    [r.f32() for _ in range(4)]  # camera colour
    objs = []
    while r.p != len(b) - HASH:
        x, y = r.i32(), r.i32()
        name = r.string()
        o = {"name": name, "x": x, "y": y}
        r.take(TRANSFORM)  # the object's own TransformSaver (comes before Snake's data)
        if name.startswith("Snake"):
            [r.f32() for _ in range(4)]  # colour
            [r.i32() for _ in range(2 * r.i32())]  # behind-tail history
            body = []
            for _ in range(r.i32()):
                t = r.take(TRANSFORM)
                px, py = struct.unpack_from("<ff", t, 0)
                body.append([round(px), round(py)])
            o["body"] = body
        objs.append(o)
    return objs


def main():
    r = R(open(sys.argv[1], "rb").read())
    [r.f32() for _ in range(4)]
    level = r.string(); r.string()
    for _ in range(r.i32()):
        r.string(); r.i16()
    for _ in range(r.i32()):
        r.string(); r.string()
    step = r.i32()
    states = [decode_state(r.take(r.i64())) for _ in range(r.i32())]
    out = {"level": level, "step": step, "states": states}
    if len(sys.argv) > 2:
        with open(sys.argv[2], "w") as f:
            json.dump(out, f, indent=1)
    print(level, "step", step, "states", len(states))
    for i, s in enumerate(states):
        print(i, " ".join(f"{o['name']}@{o['x']},{o['y']}" + (str(o['body']) if 'body' in o else '') for o in s))


if __name__ == "__main__":
    main()
