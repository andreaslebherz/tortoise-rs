"""
@brief Generates white-swing cases for melee_kat (L1 melee parity): players, creatures, pets, totems and world
bosses in both directions, all attack types, from behind, sitting, evading, stunned, immune, elemental schools
and random melee aura modifiers. Deterministic. Usage: melee_cases.py [count] > cases
"""
import random
import sys

# Aura types the white-swing formulas read, with plausible misc values.
AURAS = [
    (47, [0]), (49, [0]), (51, [0]), (52, [0]), (54, [0]), (59, [1, 2, 64, 0x7FF]), (87, [1, 4, 127]),
    (102, [1, 2, 64]), (113, [0]), (114, [0]), (123, [1, 2]), (125, [0]), (126, [0]), (127, [0]),
    (131, [1, 64]), (165, [0]), (168, [1, 64, 0x7FF]), (169, [1, 64]), (184, [0]), (185, [0]), (187, [0]),
    (188, [0]), (198, [0]), (212, [0]), (224, [0]), (14, [1, 4, 126, 127]),
]


def unit(r, player, level, side):
    """@brief key=value tokens of one unit."""
    t = [f"level={level}"]
    if player:
        t.append("player=1")
        skill = level * 5 + r.choice([0, 0, -20, 5, 15, -60])
        for i in range(3):
            t.append(f"ws{i}={max(1, skill + r.randint(-10, 10))}")
            if r.random() < 0.8:
                t.append(f"w{i}=1")
        t.append(f"def={max(1, level * 5 + r.choice([0, 0, -15, 10, 25]))}")
        t.append(f"crit={r.uniform(0, 30):.4f}")
        t.append(f"critr={r.uniform(0, 30):.4f}")
        t.append(f"dodge={r.uniform(0, 25):.4f}")
        t.append(f"parry={r.uniform(0, 20):.4f}")
        t.append(f"block={r.uniform(0, 40):.4f}")
        if r.random() < 0.6:
            t.append("canparry=1")
        if r.random() < 0.5:
            t.append("canblock=1")
        if r.random() < 0.5:
            t.append("shield=1")
        if r.random() < 0.3:
            t.append("dw=1")
        if r.random() < 0.1:
            t.append("feral=1")
        t.append(f"sbv={r.randint(0, 120)}")
        t.append(f"cmask={1 << r.randint(0, 10)}")
        t.append(f"ctype={r.choice([7, 7, 7, 1])}")
        t.append(f"pct0={r.choice([1.0, 1.0, 1.1, 1.03])}")
        t.append(f"pct1={r.choice([0.5, 0.5, 0.625])}")
        t.append(f"pct2={r.choice([1.0, 1.05])}")
    else:
        if r.random() < 0.15:
            t.append("pet=1")
        elif r.random() < 0.05:
            t.append("totem=1")
        elif r.random() < 0.1:
            t.append("boss=1")
        t.append(f"ctype={r.choice([1, 2, 3, 4, 5, 6, 7, 7, 9, 10, 11])}")
        t.append(f"xflags={r.choice([0, 0, 0, 0x4, 0x10, 0x20, 0x2000, 0x34])}")
        t.append(f"school={r.choice([1] * 6 + [2, 4, 8, 16, 32, 64])}")
        if r.random() < 0.03:
            t.append(f"immune={r.choice([1, 4, 127])}")
    lo = r.uniform(1, level * 8)
    for i in range(3):
        t.append(f"min{i}={lo:.3f}")
        t.append(f"max{i}={lo * r.uniform(1, 2.2):.3f}")
        t.append(f"at{i}={r.choice([1200, 1500, 2000, 2600, 3300, 3800])}")
    t.append(f"armor={r.choice([0, r.randint(0, 6000), r.randint(-200, 300)])}")
    for school in range(1, 7):
        if r.random() < 0.3:
            t.append(f"res{school}={r.choice([r.randint(0, 300), r.randint(-60, 40)])}")
    if r.random() < 0.15:
        t.append("standing=0")
    if r.random() < 0.05:
        t.append("evading=1")
    if r.random() < 0.05:
        t.append("stunned=1")
    if r.random() < 0.05:
        t.append("casting=1")
    if side == 1 and r.random() < 0.25:
        t.append("behind=1")
    for _ in range(r.choice([0, 0, 1, 2, 4])):
        ty, miscs = r.choice(AURAS)
        spell = r.choice([1000, 2836, 22780, 5000 + r.randint(0, 99)])
        t.append(f"aura={ty}:{r.choice(miscs)}:{r.randint(-50, 80)}:{spell}")
    return t


def main():
    count = int(sys.argv[1]) if len(sys.argv) > 1 else 3000
    r = random.Random(20261208)
    for i in range(count):
        a_player = r.random() < 0.5
        v_player = not a_player if r.random() < 0.85 else a_player
        la = r.randint(1, 63)
        lv = max(1, min(63, la + r.randint(-6, 6)))
        att = r.choice([0, 0, 0, 1, 2])
        a = unit(r, a_player, la, 0)
        v = unit(r, v_player, lv, 1)
        print(f"{r.randint(1, 2**31)} {att} {' '.join(a)} | {' '.join(v)}")


main()
