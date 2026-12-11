"""
@brief Generates proc trigger cases for proc_kat (L1 proc parity): aura spells with proc flags and chances, with
and without spell_proc_event rows (school, family, procEx, PPM, custom chance), white swings and spells as the
event, victim and attacker sides, equipment requirements, proc-from-proc, outdoors and caster-only attributes,
chance spell mods, and the hard-coded Flurry, Blind and Fear Ward cases. Deterministic.
Usage: proc_cases.py <core> [count] > cases
"""
import random
import re
import sys


def constants(core):
    """@brief NAME -> value for the enums of the spell headers."""
    out = {}
    for f in ("Spells/SpellDefines.h", "Spells/SpellAuraDefines.h", "Database/DBCEnums.h"):
        text = open(f"{core}/src/game/{f}").read()
        for m in re.finditer(r"^\s*([A-Z][A-Z0-9_]+)\s*=\s*(0x[0-9A-Fa-f]+|\d+)", text, re.M):
            out.setdefault(m.group(1), int(m.group(2), 0))
    return out


def main():
    core = sys.argv[1]
    count = int(sys.argv[2]) if len(sys.argv) > 2 else 4000
    C = constants(core)
    r = random.Random(20261210)
    flags = [1 << b for b in range(24)]
    exs = [C[n] for n in ("PROC_EX_NORMAL_HIT", "PROC_EX_CRITICAL_HIT", "PROC_EX_MISS", "PROC_EX_RESIST", "PROC_EX_DODGE",
                          "PROC_EX_PARRY", "PROC_EX_BLOCK", "PROC_EX_ABSORB", "PROC_EX_EX_TRIGGER_ALWAYS",
                          "PROC_EX_NO_PERIODIC", "PROC_EX_PERIODIC_POSITIVE", "PROC_EX_CAST_END")]
    ex3 = [C[n] for n in ("SPELL_ATTR_EX3_NO_PROC_EQUIP_REQUIREMENT", "SPELL_ATTR_EX3_NOT_A_PROC",
                          "SPELL_ATTR_EX3_CAN_PROC_FROM_PROCS", "SPELL_ATTR_EX3_ONLY_PROC_OUTDOORS",
                          "SPELL_ATTR_EX3_ONLY_PROC_ON_CASTER")]

    def bits(pool, n):
        v = 0
        for _ in range(n):
            v |= r.choice(pool)
        return v

    for _ in range(count):
        t = [f"seed={r.randint(1, 2**31)}"]
        aid = r.choice([r.randint(100, 30000)] * 20 + [6346, 52535, 2094])
        a_flags = r.choice([0, bits(flags, 1), bits(flags, 2), bits(flags, 4), bits(flags, 2)])
        t += [f"a_id={aid}", f"a_flags={a_flags}",
              f"a_chance={r.choice([0, 5, 10, 33, 50, 100, 101])}"]
        if r.random() < 0.05:
            t += ["a_icon=108", "a_vis=2759"]
        if r.random() < 0.2:
            t += [f"a_eqc={r.choice([2, 4])}", f"a_eqsub={r.choice([1, 0x40, 0x4CF, 0xFFFF])}"]
        if r.random() < 0.3:
            t.append(f"a_ex3={bits(ex3, r.randint(1, 2))}")
        if r.random() < 0.03:
            t.append(f"a_aura0={C['SPELL_AURA_ADD_TARGET_TRIGGER']}")
        effective = a_flags
        e_ex = 0
        if r.random() < 0.5:
            e_flags = r.choice([0, 0, bits(flags, 1), bits(flags, 3)])
            effective = e_flags or a_flags
            e_ex = r.choice([0, 0, bits(exs, 1), bits(exs, 2)])
            t += ["ev=1", f"e_school={r.choice([0, 0, 1, 2, 4, 126])}", f"e_fam={r.choice([0, 0, 3, 4, 8, 10])}",
                  f"e_flags={e_flags}", f"e_ex={e_ex}",
                  f"e_ppm={r.choice([0, 0, 1.0, 2.5, 7.0])}", f"e_chance={r.choice([0, 0, 0, 3.5, 20.0])}"]
        if r.random() < 0.6:
            pid = r.choice([r.randint(100, 30000)] * 12 + [2094, aid])
            t += ["ps=1", f"p_id={pid}", f"p_school={r.randint(0, 6)}", f"p_fam={r.choice([0, 3, 4, 8, 10])}",
                  f"p_mech={r.choice([0, 0, C['MECHANIC_FEAR'], 7])}"]
            if r.random() < 0.2:
                t.append(f"p_ex3={C['SPELL_ATTR_EX3_NOT_A_PROC']}")
            if r.random() < 0.2:
                t.append(f"p_int={C['SPELL_INTERNAL_APPLIES_PERIODIC_AURA']}")
        own = [b for b in flags if b & effective]
        pflag = r.choice(own) | (r.choice(flags) if r.random() < 0.3 else 0) if own and r.random() < 0.8 else bits(flags, 2)
        hit = r.choice([C["PROC_EX_NORMAL_HIT"], C["PROC_EX_CRITICAL_HIT"], C["PROC_EX_NORMAL_HIT"]])
        pex = r.choice([hit, hit, hit | bits(exs, 1), bits(exs, 1), 0, e_ex & ~C["PROC_EX_CAST_END"]])
        if e_ex & C["PROC_EX_CAST_END"] and r.random() < 0.7:
            pex |= C["PROC_EX_CAST_END"]
        t += [f"pflag={pflag}", f"pex={pex}", f"att={r.choice([0, 0, 1, 2])}"]
        if r.random() < 0.4:
            t.append("victim=1")
        if r.random() < 0.15:
            t.append("trig=1")
        if r.random() < 0.6:
            t.append("player=1")
        if r.random() < 0.05:
            t.append("extra=1")
        if r.random() < 0.05:
            t.append("nouse=1")
        if r.random() < 0.1:
            t.append("nohonor=1")
        if r.random() < 0.1:
            t.append("indoors=1")
        if r.random() < 0.1:
            t.append("othercaster=1")
        for slot in range(3):
            t.append(f"at{slot}={r.choice([1200, 1500, 2000, 2600, 3800])}")
            if r.random() < 0.7:
                t.append(f"w{slot}={r.choice([2, 2, 4])}:{r.randint(0, 15)}:{int(r.random() < 0.1)}")
        if r.random() < 0.15:
            t.append(f"cm={r.randint(-5, 20)}:{r.randint(-20, 50)}")
        print(" ".join(t))


main()
