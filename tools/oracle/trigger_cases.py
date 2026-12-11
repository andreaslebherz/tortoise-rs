"""
@brief Generates proc handler cases for trigger_kat (L1 proc handler parity): one triggered aura holder with one
to three effects of the aura types that have a proc handler (and some without), with and without spell_proc_event
rows, affect masks, charges, cooldowns, target aura state, item and boss special cases, proc spells of every
school and cost, and both units alive or dead. Viscidus Freeze (25937) is left out (boss script, not ported).
Deterministic. Usage: trigger_cases.py [count] > cases
"""
import random
import sys

HANDLED = [4, 13, 18, 22, 26, 42, 43, 60, 65, 72, 73, 74, 77, 85, 109, 112, 117, 138, 149, 224, 226]
OTHER = [3, 8, 29, 79, 99]
SPECIAL = {
    4: [7131, 9799, 25988, 21063, 24658, 24661, 28764, 27539],
    42: [23780, 27522, 31255, 28200],
    109: [17768, 24392, 14179],
}
TRIGGERS = [7099, 20233, 14189, 14157]
KNOWN = [23781, 29471, 27526, 22588, 17941, 25997, 21064, 28765, 28766, 28768, 28769, 28770, 27533, 27534, 27535,
         27536, 27538, 27540]


def main():
    count = int(sys.argv[1]) if len(sys.argv) > 1 else 4000
    r = random.Random(20261211)
    for _ in range(count):
        t = [f"seed={r.randint(1, 2**31)}"]
        main_type = r.choice(HANDLED * 3 + OTHER)
        aid = r.choice(SPECIAL.get(main_type, []) + [r.randint(100, 30000)] * 3)
        fam = r.choice([0, 0, 3, 6, 8, r.randint(0, 10)])
        if aid in SPECIAL.get(main_type, []) and r.random() < 0.8:
            fam = 0
        ff = r.choice([0, 1 << 7, 1 << 1, 1 << 22, r.getrandbits(40)])
        t += [f"a_id={aid}", f"a_fam={fam}", f"a_ff={ff:x}"]
        if r.random() < 0.05:
            t += ["a_icon=108", "a_vis=2759"]
        attr = 0
        if r.random() < 0.2:
            attr |= 0x40
        if r.random() < 0.3:
            attr |= 0x4000000
        if attr:
            t.append(f"a_attr={attr}")
        if r.random() < 0.15:
            t.append(f"a_tas={r.choice([2, 2, 3])}")
        t.append(f"a_bp0={r.choice([-1, 0, 5, 10, 50, 100, 800])}")
        effs = sorted(r.sample(range(3), r.choice([1, 1, 1, 2, 3])))
        for i, e in enumerate(effs):
            typ = main_type if i == 0 else r.choice(HANDLED + OTHER)
            t.append(f"aura{e}={typ}:{r.choice([0, -5, 3, 10, 25, 100])}:{r.choice([0, 1, 2, 4, 6, 0x7f, 4309, r.randint(0, 30)])}")
            if r.random() < 0.7:
                t.append(f"a_trig{e}={r.choice(TRIGGERS + [r.randint(1000, 30000)] * 4)}")
            if r.random() < 0.15:
                t.append(f"a_ii{e}={r.getrandbits(16)}")
            if r.random() < 0.15:
                t.append(f"affect{e}={r.getrandbits(20):x}")
        if r.random() < 0.6:
            masks = [r.choice([0, 0, r.getrandbits(24)]) for _ in range(3)]
            ex = r.choice([0, 0, 1, 2, 3, 0x10000, 0x40, 0x401, 0x14, r.getrandbits(12)])
            t.append(f"ev={r.choice([0, 0, 1, 4, 0x7e])}:{ex:x}:{masks[0]:x}:{masks[1]:x}:{masks[2]:x}:{r.choice([0, 0, 5])}")
        t.append(f"charges={r.choice([0, 0, 1, 2, 3])}")
        t.append(f"caster={r.randint(1, 50)}")
        if r.random() < 0.3:
            t.append(f"item={r.randint(100, 200)}")
        if r.random() < 0.8 or aid == 24658:
            t += [f"p_id={r.randint(1, 30000)}", f"p_school={r.randint(0, 6)}", f"p_fam={r.choice([0, 6, 3, 8])}",
                  f"p_ff={r.choice([0, 1 << 22, r.getrandbits(30)]):x}", f"p_mech={r.choice([0, 1, 5, 12])}",
                  f"p_dc={r.choice([0, 1, 1, 2, 3])}", f"p_mana={r.choice([0, 0, 50])}", f"p_manapct={r.choice([0, 0, 10])}",
                  f"p_int={r.choice([0, 128])}", f"p_e0={r.choice([0, 2, 77])}", f"p_ct={r.choice([0, 0, 1500])}",
                  f"p_co0={r.choice([-1, 0, 0.43])}"]
        spells = set()
        for tok in t:
            if tok.startswith("a_trig"):
                spells.add(int(tok.split("=")[1]))
        spells |= set(r.sample(KNOWN, 8))
        for s in sorted(spells):
            if r.random() < 0.9:
                t.append(f"spell={s}:{r.randint(0, 1)}")
        t.append(f"flag={r.choice([1 << r.randint(0, 20), r.getrandbits(21)])}")
        t.append(f"ex={r.choice([1, 2, 4, 0x40, 0x400, 0x41, r.getrandbits(12)])}")
        t.append(f"amount={r.choice([0, 0, 15, 120, 900])}")
        t.append(f"orig={r.choice([0, 200, 1500])}")
        for k, p in (("o_player", 0.5), ("o_creature", 0.3), ("o_rage", 0.4), ("o_casting", 0.3), ("o_armor", 0.5), ("hl20", 0.5)):
            t.append(f"{k}={int(r.random() < p)}")
        t += [f"o_alive={int(r.random() < 0.9)}", f"o_level={r.choice([1, 8, 9, 30, 60])}", f"o_maxhp={r.choice([100, 3000])}"]
        if main_type == 226 and r.random() < 0.7:
            t += [f"flag={r.choice([0x20, 0x80, 0x400, 0x2000])}", "o_rage=1", "o_player=1"]
        victim = r.choice(["other"] * 8 + ["self", "none"])
        if main_type == 109 and victim == "none":
            victim = "other"
        t += [f"victim={victim}", f"v_alive={int(r.random() < 0.85)}"]
        for tok in list(t):
            if tok.startswith("a_trig") and r.random() < 0.2:
                t.append(f"cd={tok.split('=')[1]}")
        if r.random() < 0.1:
            t.append(f"cd={aid + 65535}")
        print(" ".join(t))


main()
