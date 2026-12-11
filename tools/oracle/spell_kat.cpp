/**
 * @brief L1 spell formula parity: runs the reference spell hit, crit, damage and healing bonus functions on harness
 * units. Input, one case per line:
 *   <seed> <base amount> <effect index> | <caster key=value ...> | <victim key=value ...> | <spell key=value ...>
 * Output per line: magic hit chance, hit result, crit (-1 when not rolled), damage done, damage taken, crit damage,
 * DoT done, DoT taken, heal done, heal taken, cast time for bonus (direct, DoT), max ticks, default coefficient
 * (direct, DoT) as float bits.
 */

#include "spell_kat_stubs.h"

#include <cstring>
#include <iostream>
#include <sstream>
#include <string>

MTRand* katRand = nullptr;

/** @brief Applies one key=value input to a unit. */
static void SetUnit(KatData& d, std::string const& key, std::string const& v)
{
    auto u = [&]() { return uint32(std::stoul(v)); };
    auto b = [&]() { return v == "1"; };
    if (key == "player") d.player = b();
    else if (key == "boss") d.worldboss = b();
    else if (key == "alive") d.alive = b();
    else if (key == "evading") d.evading = b();
    else if (key == "level") d.level = u();
    else if (key == "cls") d.cls = u();
    else if (key == "ctype") d.creature_type = u();
    else if (key == "rank") d.rank = u();
    else if (key == "mschool") d.melee_school_mask = u();
    else if (key == "armor") d.armor = int32(std::stol(v));
    else if (key.size() == 4 && key.compare(0, 3, "res") == 0) d.resist[key[3] - '0'] = int32(std::stol(v));
    else if (key.size() == 3 && key.compare(0, 2, "st") == 0) d.stat[key[2] - '0'] = std::stof(v);
    else if (key == "aura")
    {
        // type:misc:amount:spell:eqclass:invmask:family:flags(hex):visual:effindex:affect(hex)
        uint32 type, spell, family, visual, eff;
        int32 misc, amount, eqclass, invmask;
        unsigned long long flags, affect = 0;
        std::sscanf(v.c_str(), "%u:%d:%d:%u:%d:%d:%u:%llx:%u:%u:%llx", &type, &misc, &amount, &spell, &eqclass, &invmask, &family,
                    &flags, &visual, &eff, &affect);
        Aura a;
        a.mod.m_miscvalue = misc;
        a.mod.m_amount = amount;
        a.proto.Id = spell;
        a.proto.EquippedItemClass = eqclass;
        a.proto.EquippedItemInventoryTypeMask = invmask;
        a.proto.SpellFamilyName = family;
        a.proto.SpellFamilyFlags = flags;
        a.proto.SpellVisual = visual;
        a.effIndex = eff;
        a.affect = affect;
        d.auras.emplace_back(type, a);
    }
    else if (key == "mod")
    {
        // op:flat:pct
        int op, flat, pct;
        std::sscanf(v.c_str(), "%d:%d:%d", &op, &flat, &pct);
        d.spell_mods[op] = KatSpellMod{flat, pct};
    }
    else
    {
        std::fprintf(stderr, "spell_kat: unknown unit key %s\n", key.c_str());
        std::exit(1);
    }
}

/** @brief Applies one key=value input to the spell. */
static void SetSpell(SpellEntry& s, std::string const& key, std::string const& v)
{
    auto u = [&]() { return uint32(std::stoul(v)); };
    auto i = [&]() { return int32(std::stol(v)); };
    int idx = key.empty() ? 0 : key.back() - '0';
    std::string base = key.substr(0, key.size() - 1);
    if (key == "id") s.Id = u();
    else if (key == "school") s.School = u();
    else if (key == "dispel") s.Dispel = u();
    else if (key == "mech") s.Mechanic = u();
    else if (key == "a0") s.Attributes = u();
    else if (key == "a1") s.AttributesEx = u();
    else if (key == "a2") s.AttributesEx2 = u();
    else if (key == "a3") s.AttributesEx3 = u();
    else if (key == "a4") s.AttributesEx4 = u();
    else if (key == "slvl") s.spellLevel = u();
    else if (key == "range") s.rangeIndex = u();
    else if (key == "eqc") s.EquippedItemClass = i();
    else if (key == "eqsub") s.EquippedItemSubClassMask = i();
    else if (key == "eqinv") s.EquippedItemInventoryTypeMask = i();
    else if (key == "fam") s.SpellFamilyName = u();
    else if (key == "ff") s.SpellFamilyFlags = std::stoull(v, nullptr, 16);
    else if (key == "dc") s.DmgClass = u();
    else if (key == "custom") s.Custom = u();
    else if (key == "ct") s.katCastTime = u();
    else if (key == "dur") s.katDuration = i();
    else if (key == "pos") s.katPositive = v == "1";
    else if (key == "aoe") s.katAoe = v == "1";
    else if (key == "bin") s.katBinary = v == "1";
    else if (base == "e") s.Effect[idx] = u();
    else if (base == "ta") s.EffectImplicitTargetA[idx] = u();
    else if (base == "tb") s.EffectImplicitTargetB[idx] = u();
    else if (base == "au") s.EffectApplyAuraName[idx] = u();
    else if (base == "amp") s.EffectAmplitude[idx] = u();
    else if (base == "co") s.EffectBonusCoefficient[idx] = std::stof(v);
    else
    {
        std::fprintf(stderr, "spell_kat: unknown spell key %s\n", key.c_str());
        std::exit(1);
    }
}

/** @brief Float bits as hex. */
static uint32 Bits(float f)
{
    uint32 b;
    std::memcpy(&b, &f, 4);
    return b;
}

int main()
{
    std::string line;
    while (std::getline(std::cin, line))
    {
        std::istringstream in(line);
        uint32 seed, eff;
        int32 amount;
        in >> seed >> amount >> eff;
        Unit units[2];
        SpellEntry spell;
        int side = -1;
        std::string tok;
        while (in >> tok)
        {
            if (tok == "|")
            {
                ++side;
                continue;
            }
            auto eq = tok.find('=');
            if (side < 2)
                SetUnit(units[side].kat, tok.substr(0, eq), tok.substr(eq + 1));
            else
                SetSpell(spell, tok.substr(0, eq), tok.substr(eq + 1));
        }
        for (Unit& u : units)
        {
            u.KatFinish();
            u.katSpell = &spell;
            if (u.IsPlayer())
                for (uint32 school = 0; school < MAX_SPELL_SCHOOL; ++school)
                    u.UpdateSpellCritChance(school);
        }
        Unit& a = units[0];
        Unit& v = units[1];
        SpellEffectIndex index = SpellEffectIndex(eff);
        MTRand rand;
        katRand = &rand;

        int32 hitChance = a.MagicSpellHitChance(&v, &spell);
        rand.seed(seed);
        int hit = int(a.MagicSpellHitResult(&v, &spell));
        int crit = -1;
        if (spell.DmgClass == SPELL_DAMAGE_CLASS_NONE || spell.DmgClass == SPELL_DAMAGE_CLASS_MAGIC)
        {
            rand.seed(seed + 1);
            crit = a.IsSpellCrit(&v, &spell, spell.GetSpellSchoolMask()) ? 1 : 0;
        }
        uint32 done = a.SpellDamageBonusDone(&v, &spell, index, uint32(amount), SPELL_DIRECT_DAMAGE);
        uint32 taken = v.SpellDamageBonusTaken(&a, &spell, index, done, SPELL_DIRECT_DAMAGE);
        uint32 critDamage = a.SpellCriticalDamageBonus(&spell, taken, &v);
        uint32 dotDone = a.SpellDamageBonusDone(&v, &spell, index, uint32(amount), DOT);
        uint32 dotTaken = v.SpellDamageBonusTaken(&a, &spell, index, dotDone, DOT);
        uint32 healDone = a.SpellHealingBonusDone(&v, &spell, index, amount, HEAL);
        uint32 healTaken = v.SpellHealingBonusTaken(&a, &spell, index, int32(healDone), HEAL);
        std::printf("%d %d %d %u %u %u %u %u %u %u %u %u %u %08x %08x\n", hitChance, hit, crit, done, taken, critDamage, dotDone,
                    dotTaken, healDone, healTaken, spell.GetCastTimeForBonus(SPELL_DIRECT_DAMAGE), spell.GetCastTimeForBonus(DOT),
                    uint32(spell.GetAuraMaxTicks()), Bits(spell.CalculateDefaultCoefficient(SPELL_DIRECT_DAMAGE)),
                    Bits(spell.CalculateDefaultCoefficient(DOT)));
    }
}
