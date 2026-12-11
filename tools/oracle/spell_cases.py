"""
@brief Generates spell formula cases for spell_kat (L1 spell parity): player and creature casters on players and
creatures, magic and physical schools, direct, periodic, leech, heal and area spells, channels, binary spells,
attribute flags, spell mods and random caster/victim aura modifiers. Constants are read from the reference headers.
Deterministic. Usage: spell_cases.py <core> [count] > cases
"""
import random
import re
import sys


def constants(core):
    """@brief NAME -> value for the enums of SpellDefines.h and SpellAuraDefines.h."""
    out = {}
    for f in ("Spells/SpellDefines.h", "Spells/SpellAuraDefines.h", "Spells/SpellClassMask.h", "Database/DBCEnums.h"):
        text = open(f"{core}/src/game/{f}").read()
        for m in re.finditer(r"^\s*([A-Z][A-Z0-9_]+)\s*=\s*(0x[0-9A-Fa-f]+|\d+)", text, re.M):
            out.setdefault(m.group(1), int(m.group(2), 0))
    return out


def main():
    core = sys.argv[1]
    count = int(sys.argv[2]) if len(sys.argv) > 2 else 3000
    C = constants(core)
    r = random.Random(20261209)

    caster_auras = [
        ("SPELL_AURA_MOD_DAMAGE_PERCENT_DONE", "school"), ("SPELL_AURA_MOD_DAMAGE_DONE", "school"),
        ("SPELL_AURA_MOD_DAMAGE_DONE_VERSUS", "ctype"), ("SPELL_AURA_MOD_DAMAGE_DONE_CREATURE", "ctype"),
        ("SPELL_AURA_MOD_SPELL_DAMAGE_OF_INTELLECT_PERCENT", "school"), ("SPELL_AURA_MOD_SPELL_DAMAGE_OF_STAT_PERCENT", "school"),
        ("SPELL_AURA_MOD_FLAT_SPELL_DAMAGE_VERSUS", "ctype"), ("SPELL_AURA_MOD_SPELL_CRIT_CHANCE", "none"),
        ("SPELL_AURA_MOD_SPELL_CRIT_CHANCE_SCHOOL", "school"), ("SPELL_AURA_MOD_SPELL_HIT_CHANCE", "none"),
        ("SPELL_AURA_MOD_HEALING_DONE", "school"), ("SPELL_AURA_MOD_HEALING_DONE_PERCENT", "none"),
        ("SPELL_AURA_MOD_SPELL_HEALING_OF_STAT_PERCENT", "school"), ("SPELL_AURA_MOD_SPELL_HEALING_OF_ARMOR_PERCENT", "school"),
        ("SPELL_AURA_MOD_TARGET_RESISTANCE", "school"), ("SPELL_AURA_MOD_CRIT_PERCENT_VERSUS", "ctype"),
    ]
    victim_auras = [
        ("SPELL_AURA_MOD_ATTACKER_SPELL_HIT_CHANCE", "school"), ("SPELL_AURA_MOD_AOE_AVOIDANCE", "none"),
        ("SPELL_AURA_MOD_MECHANIC_RESISTANCE", "mech"), ("SPELL_AURA_MOD_DEBUFF_RESISTANCE", "dispel"),
        ("SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN", "school"), ("SPELL_AURA_MOD_AOE_DAMAGE_PERCENT_TAKEN", "none"),
        ("SPELL_AURA_MOD_PERIODIC_DAMAGE_PERCENT_TAKEN", "none"), ("SPELL_AURA_MOD_DAMAGE_TAKEN", "school"),
        ("SPELL_AURA_MOD_CRIT_DAMAGE_BONUS_TAKEN", "none"), ("SPELL_AURA_MOD_ATTACKER_SPELL_CRIT_CHANCE", "school"),
        ("SPELL_AURA_MOD_HEALING_PCT", "none"), ("SPELL_AURA_MOD_HEALING", "school"),
    ]
    mods = ["SPELLMOD_DAMAGE", "SPELLMOD_DOT", "SPELLMOD_CRITICAL_CHANCE", "SPELLMOD_RESIST_MISS_CHANCE",
            "SPELLMOD_SPELL_BONUS_DAMAGE", "SPELLMOD_CRIT_DAMAGE_BONUS"]

    def misc(kind):
        if kind == "school":
            return r.choice([1, 2, 4, 8, 16, 32, 64, 126, 127])
        if kind == "ctype":
            return r.choice([1, 2, 64, 0x7FF])
        if kind == "mech":
            return r.choice([0, 1, 5, 12, 17])
        if kind == "dispel":
            return r.choice([0, 1, 2, 3, 4])
        return 0

    families = [C["SPELLFAMILY_PRIEST"], C["SPELLFAMILY_DRUID"], C["SPELLFAMILY_SHAMAN"], C["SPELLFAMILY_HUNTER"],
                C["SPELLFAMILY_MAGE"], C["SPELLFAMILY_PALADIN"]]

    def class_script():
        """@brief An OVERRIDE_CLASS_SCRIPTS aura of a spell family with an affect mask."""
        misc = r.choice([5066, 5067, 5068, 4418, 4554, 4555, 4415, 3736, 5069, 5065, 849])
        spell = 6000 + r.randint(0, 49)
        return (f"aura={C['SPELL_AURA_OVERRIDE_CLASS_SCRIPTS']}:{misc}:{r.randint(1, 40)}:{spell}:-1:0:"
                f"{r.choice(families)}:0:0:0:{r.choice([1, 2, 0x40, 0x41, 0xFF]):x}")

    def aura(name, kind):
        spell = r.choice([1000, 5000 + r.randint(0, 99)])
        # Item requirements belong to the aura spell: the same id always has the same ones.
        eqclass = [-1, -1, -1, 2, 4][spell % 5] if spell != 1000 else -1
        invmask = [0, 0, 0x1000][spell % 3] if spell != 1000 else 0
        return f"aura={C[name]}:{misc(kind)}:{r.randint(-40, 60)}:{spell}:{eqclass}:{invmask}:0:0:0:0"

    def unit(player, level, side):
        t = [f"level={level}"]
        if player:
            t.append("player=1")
            t.append(f"cls={r.choice([1, 2, 3, 4, 5, 7, 8, 9, 11])}")
            t.append(f"ctype={r.choice([7, 7, 7, 1])}")
        else:
            if r.random() < 0.1:
                t.append("boss=1")
            t.append(f"ctype={r.choice([1, 2, 3, 4, 5, 6, 7, 7, 9, 10])}")
            t.append(f"rank={r.choice([0, 0, 0, 1, 2, 3, 4])}")
        if r.random() < 0.2:
            t.append(f"mschool={r.choice([1, 2, 4, 3])}")
        for s in range(5):
            t.append(f"st{s}={r.uniform(10, 400):.3f}")
        t.append(f"armor={r.choice([0, r.randint(0, 6000), r.randint(-200, 300)])}")
        for school in range(1, 7):
            if r.random() < 0.3:
                t.append(f"res{school}={r.choice([r.randint(0, 300), r.randint(-60, 40)])}")
        if side == 1 and r.random() < 0.03:
            t.append("evading=1")
        if side == 1 and r.random() < 0.03:
            t.append("alive=0")
        pool = caster_auras if side == 0 else victim_auras
        for _ in range(r.choice([0, 1, 2, 3, 5])):
            t.append(aura(*r.choice(pool)))
        if side == 0:
            for _ in range(r.choice([0, 0, 1, 2])):
                t.append(class_script())
            if r.random() < 0.1:
                t.append(f"aura={C['SPELL_AURA_DUMMY']}:0:0:51578:-1:0:0:0:0:0:0")
        elif r.random() < 0.15:
            renew = 1 << C["CF_PRIEST_RENEW"]
            t.append(f"aura={C['SPELL_AURA_PERIODIC_HEAL']}:0:50:139:-1:0:{C['SPELLFAMILY_PRIEST']}:{r.choice([renew, 1]):x}:0:0:0")
        if player and side == 0:
            for _ in range(r.choice([0, 0, 1, 2, 3])):
                t.append(f"mod={C[r.choice(mods)]}:{r.choice([0, r.randint(-5, 20)])}:{r.choice([0, r.randint(-20, 50)])}")
        return t

    aoe_targets = [C["TARGET_ENUM_UNITS_ENEMY_AOE_AT_SRC_LOC"], C["TARGET_ENUM_UNITS_PARTY_WITHIN_CASTER_RANGE"]]
    direct = ["SPELL_EFFECT_SCHOOL_DAMAGE", "SPELL_EFFECT_HEAL", "SPELL_EFFECT_HEALTH_LEECH", "SPELL_EFFECT_POWER_DRAIN",
              "SPELL_EFFECT_POWER_BURN", "SPELL_EFFECT_ENVIRONMENTAL_DAMAGE", "SPELL_EFFECT_DUMMY"]
    aura_names = ["SPELL_AURA_PERIODIC_DAMAGE", "SPELL_AURA_PERIODIC_HEAL", "SPELL_AURA_PERIODIC_LEECH", "SPELL_AURA_DUMMY",
                  "SPELL_AURA_MOD_DECREASE_SPEED", "SPELL_AURA_MOD_CONFUSE", "SPELL_AURA_MOD_STUN", "SPELL_AURA_MOD_ROOT",
                  "SPELL_AURA_MOD_RESISTANCE"]

    def spell():
        t = [f"id={r.randint(100, 30000)}", f"school={r.choice([0, 0, 1, 2, 3, 4, 5, 6])}"]
        t.append(f"dc={r.choice([0, 1, 1, 1, 1, 2, 3])}")
        t.append(f"dispel={r.choice([0, 1, 2, 3, 4])}")
        t.append(f"mech={r.choice([0, 0, 0, 1, 5, 12, 17])}")
        a0 = C["SPELL_ATTR_PASSIVE"] if r.random() < 0.05 else 0
        a1 = r.choice([0] * 8 + [C["SPELL_ATTR_EX_CHANNELED_1"], C["SPELL_ATTR_EX_CHANNELED_2"]])
        a2 = C["SPELL_ATTR_EX2_CANT_CRIT"] if r.random() < 0.05 else 0
        a3 = 0
        if r.random() < 0.05:
            a3 |= C["SPELL_ATTR_EX3_ALWAYS_HIT"]
        if r.random() < 0.04:
            a3 |= C["SPELL_ATTR_EX3_IGNORE_CASTER_MODIFIERS"]
        a4 = C["SPELL_ATTR_EX4_IGNORE_RESISTANCES"] if r.random() < 0.03 else 0
        if r.random() < 0.03:
            a4 |= C["SPELL_ATTR_EX4_IGNORE_DAMAGE_TAKEN_MODIFIERS"]
        t += [f"a0={a0}", f"a1={a1}", f"a2={a2}", f"a3={a3}", f"a4={a4}"]
        fam = r.random()
        if fam < 0.25:
            t += [f"fam={r.choice(families)}", f"ff={r.choice([1, 2, 0x40, 0x41, 0x80, 0xFF]):x}"]
        elif fam < 0.33:
            t += [f"fam={C['SPELLFAMILY_PALADIN']}", f"ff={1 << C['CF_PALADIN_SEALS']:x}"]
        elif fam < 0.36:
            t += [f"fam={C['SPELLFAMILY_MAGE']}", f"ff={1 << C['CF_MAGE_IGNITE']:x}"]
        elif fam < 0.38:
            t[0] = "id=20424"
            t.append(f"fam={C['SPELLFAMILY_PALADIN']}")
        t.append(f"slvl={r.choice([0, r.randint(1, 20), r.randint(1, 60)])}")
        if r.random() < 0.1:
            t += ["eqc=2", f"eqsub={r.choice([1 << 19, 0x3FFF])}"]
        if r.random() < 0.03:
            t.append(f"custom={C['SPELL_CUSTOM_FIXED_DAMAGE']}")
        for i in range(3):
            if i > 0 and r.random() < 0.5:
                continue
            if r.random() < 0.5:
                t.append(f"e{i}={C[r.choice(direct)]}")
            else:
                t.append(f"e{i}={C['SPELL_EFFECT_APPLY_AURA']}")
                t.append(f"au{i}={C[r.choice(aura_names)]}")
                t.append(f"amp{i}={r.choice([0, 1000, 2000, 3000, 5000])}")
            if r.random() < 0.15:
                t.append(f"ta{i}={r.choice(aoe_targets)}")
            if r.random() < 0.05:
                t.append(f"tb{i}={r.choice(aoe_targets)}")
            if r.random() < 0.3:
                t.append(f"co{i}={r.choice([0.0, 0.1, 0.4286, 0.8571, 1.0])}")
        t.append(f"ct={r.choice([0, 0, 1000, 1500, 2000, 2500, 3000, 3500, 5000, 10000])}")
        t.append(f"dur={r.choice([0, 0, -1, 3000, 12000, 15000, 18000, 21000, 24000, 30000, 45000])}")
        if r.random() < 0.15:
            t.append("pos=1")
        if r.random() < 0.15:
            t.append("aoe=1")
        if r.random() < 0.2:
            t.append("bin=1")
        return t

    for _ in range(count):
        a_player = r.random() < 0.6
        v_player = r.random() < 0.4
        la = r.randint(1, 63)
        lv = max(1, min(63, la + r.randint(-6, 8)))
        a = unit(a_player, la, 0)
        v = unit(v_player, lv, 1)
        eff = r.choice([0, 0, 0, 1, 2])
        amount = r.choice([r.randint(0, 50), r.randint(50, 2000), r.randint(-20, 0)])
        print(f"{r.randint(1, 2**31)} {amount} {eff} | {' '.join(a)} | {' '.join(v)} | {' '.join(spell())}")


main()
