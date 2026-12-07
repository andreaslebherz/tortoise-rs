"""@brief Path parity queries from creature spawns: "map sx sy sz ex ey ez straight" (floats as hex bits).

Start at a spawn; end at another spawn 5-60 yards away (a creature chasing its neighbour) or at a random
point up to 40 yards away at the start height (targets off the mesh, incomplete paths).
Usage: python3 -I path_queries.py <spawns tsv: map x y z> <count> <seed>
"""
import math
import random
import struct
import sys


def bits(v):
    """@brief Float to its 32-bit pattern in hex."""
    return '%08x' % struct.unpack('<I', struct.pack('<f', v))[0]


def main():
    """@brief Prints the queries."""
    rows = [l.split('\t') for l in open(sys.argv[1]) if l.strip()]
    spawns = [(int(r[0]), float(r[1]), float(r[2]), float(r[3])) for r in rows]
    count, rng = int(sys.argv[2]), random.Random(int(sys.argv[3]))
    cells = {}
    for s in spawns:
        cells.setdefault((s[0], int(s[1] // 60), int(s[2] // 60)), []).append(s)
    out = 0
    while out < count:
        a = rng.choice(spawns)
        if rng.random() < 0.7:
            near = [b for dx in (-1, 0, 1) for dy in (-1, 0, 1)
                    for b in cells.get((a[0], int(a[1] // 60) + dx, int(a[2] // 60) + dy), [])
                    if 5 <= math.dist(a[1:], b[1:]) <= 60]
            if not near:
                continue
            b = rng.choice(near)
            end = (b[1], b[2], b[3])
        else:
            ang, d = rng.uniform(0, 2 * math.pi), rng.uniform(2, 40)
            end = (a[1] + d * math.cos(ang), a[2] + d * math.sin(ang), a[3])
        straight = 1 if rng.random() < 0.15 else 0
        f = lambda v: bits(struct.unpack('<f', struct.pack('<f', v))[0])
        print(a[0], f(a[1]), f(a[2]), f(a[3]), f(end[0]), f(end[1]), f(end[2]), straight)
        out += 1


main()
