"""
@brief Generates proc script cases for script_kat (L1 proc script parity): every ported scripts/spells hook with
random proc spells (family, flags, direct damage), flags, crits, damage up to overflow range, owner and victim
auras, health around the 20 % Execute line, armor reductions, facing, crowd control, a second enemy or none,
Vampiric Touch ranks and Book of Prayer chains. Deterministic. Usage: script_cases.py [count] > cases
"""
import random
import sys

PROC = {
    "spell_warrior_flurry": [12966, 12967, 12968, 12969, 12970],
    "spell_warrior_blood_drinker": [51623, 51624, 51625],
    "spell_warrior_sweeping_strikes": [12292, 18765],
    "spell_adrift_strikes": [r for r in range(50000, 50003)],
    "spell_warrior_retaliation": [20230],
    "spell_priest_book_of_prayer": [52943, 52944],
    "spell_priest_vampiric_embrace": [15286],
    "spell_priest_shadowguard": [18137, 19308, 19309, 19310, 19311, 19312, 4444],
    "spell_priest_blessed_recovery": [27811, 27815, 27816, 4445],
    "spell_priest_elunes_grace": [2651, 19289, 19291],
}
CHECK = {
    "spell_priest_inspiration": [14892, 15362, 15363],
    "spell_priest_book_of_prayer": [52943, 52944],
}
ENRAGED = [12328, 1719, 12880, 14201, 14202, 14203, 14204]
SPECIAL_PROC = [26654, 12723, 1680, 20647, 52942, 2054, 2050]


def proc_spell(r, t):
    """@brief An optional proc spell."""
    if r.random() < 0.15:
        return None
    pid = r.choice(SPECIAL_PROC + [r.randint(100, 30000)] * 4)
    t.append(f"p_id={pid}")
    t.append(f"p_fam={r.choice([0, 4, 6, 6, r.randint(0, 11)])}")
    t.append(f"p_ff={r.choice([0, 1 << r.randint(0, 63), 1 << r.randint(8, 13), r.getrandbits(64)]):x}")
    t.append(f"p_int={r.choice([0, 32, 32, r.getrandbits(8)])}")
    return pid


def main():
    count = int(sys.argv[1]) if len(sys.argv) > 1 else 3000
    r = random.Random(20261211)
    for _ in range(count):
        check = r.random() < 0.2
        script = r.choice(list(CHECK if check else PROC))
        t = [f"hook={'check' if check else 'proc'}", f"script={script}"]
        aid = r.choice((CHECK if check else PROC)[script])
        eff = r.randint(0, 2)
        t += [f"a_id={aid}", f"eff={eff}", f"a_trig={r.randint(1, 30000)}"]
        t.append(f"atype={r.choice([65, 65, 42, 4, r.randint(0, 226)])}")
        t.append(f"amount={r.choice([r.randint(-5, 120), r.randint(0, 10**6), -1])}")
        victim = r.choice(["alive", "alive", "alive", "dead", "none"])
        t.append(f"caster={r.choice([9, 9, 1, 5])}")
        pid = proc_spell(r, t)
        t.append(f"flag={r.choice([0, 0x4000, 0x14, r.getrandbits(20)])}")
        t.append(f"ex={r.choice([0, 2, 1, r.getrandbits(16)])}")
        t.append(f"damage={r.choice([0, r.randint(1, 3000), r.randint(1, 3000), r.randint(10**6, 5 * 10**7)])}")
        if script == "spell_priest_book_of_prayer" and pid is not None:
            first = r.choice([pid, pid, r.randint(100, 30000)])
            t.append(f"first={first}")
            t.append(f"state={r.choice([0, first, r.randint(100, 30000)])}")
        t.append(f"o_maxhp={r.choice([r.randint(1, 9000), r.randint(10**6, 3 * 10**6)])}")
        t.append(f"o_agi={r.uniform(0, 400):.3f}")
        t.append(f"o_cost={r.choice([0, r.randint(1, 900)])}")
        t.append(f"o_face={r.choice([1, 1, 0])}")
        t.append(f"o_cc={r.choice([0, 0, 1])}")
        for a in r.sample(ENRAGED + [45557, 45558, 999], r.randint(0, 2)):
            t.append(f"o_aura={a}")
        t.append(f"victim={victim}")
        if victim != "none":
            t.append(f"v_pct={r.choice([20.0, 19.99, 20.01, r.uniform(0, 100)]):.2f}")
            t.append(f"v_armor={r.randint(1, 100)}")
            for a in r.sample([45557, 45558, 12880, 999], r.randint(0, 2)):
                t.append(f"v_aura={a}")
        if r.random() < 0.7:
            t.append("enemy=1")
            t.append(f"e_pct={r.choice([20.0, 19.99, 20.01, r.uniform(0, 100)]):.2f}")
            t.append(f"e_armor={r.randint(1, 100)}")
        for k in ("r1", "r2"):
            if r.random() < 0.8:
                t.append(f"{k}={r.randint(-1, 20)}:{r.choice([0, 1, r.randint(0, 5)])}")
        print(" ".join(t))


main()
