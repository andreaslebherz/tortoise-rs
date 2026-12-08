/**
 * @brief L1 melee formula parity: runs the reference `CalculateMeleeDamage` (and the chance functions it uses)
 * on harness units. Input, one swing per line:
 *   <seed> <attack type> <attacker key=value ...> | <victim key=value ...>
 * Keys: see `Set`. Output per line: hit info, outcome, damage, target state, blocked, clean damage, resist, then miss, crit, dodge,
 * parry and block chances as float bits.
 */

#include "melee_kat_stubs.h"

#include <cstring>
#include <iostream>
#include <sstream>
#include <string>

MTRand* katRand = nullptr;

/** @brief Applies one key=value input to a unit. */
static void Set(KatData& d, std::string const& key, std::string const& v)
{
    auto u = [&]() { return uint32(std::stoul(v)); };
    auto f = [&]() { return std::stof(v); };
    auto b = [&]() { return v == "1"; };
    if (key == "player") d.player = b();
    else if (key == "pet") d.pet = b();
    else if (key == "totem") d.totem = b();
    else if (key == "boss") d.worldboss = b();
    else if (key == "feral") d.feral = b();
    else if (key == "standing") d.standing = b();
    else if (key == "evading") d.evading = b();
    else if (key == "stunned") d.stunned = b();
    else if (key == "casting") d.casting = b();
    else if (key == "behind") d.behind = b();
    else if (key == "canparry") d.can_parry = b();
    else if (key == "canblock") d.can_block = b();
    else if (key == "shield") d.shield = b();
    else if (key == "dw") d.dual_wield = b();
    else if (key == "w0") d.has_weapon[0] = b();
    else if (key == "w1") d.has_weapon[1] = b();
    else if (key == "w2") d.has_weapon[2] = b();
    else if (key == "level") d.level = u();
    else if (key == "def") d.defense = u();
    else if (key == "ws0") d.weapon_skill[0] = u();
    else if (key == "ws1") d.weapon_skill[1] = u();
    else if (key == "ws2") d.weapon_skill[2] = u();
    else if (key == "min0") d.floats[UNIT_FIELD_MINDAMAGE] = f();
    else if (key == "max0") d.floats[UNIT_FIELD_MAXDAMAGE] = f();
    else if (key == "min1") d.floats[UNIT_FIELD_MINOFFHANDDAMAGE] = f();
    else if (key == "max1") d.floats[UNIT_FIELD_MAXOFFHANDDAMAGE] = f();
    else if (key == "min2") d.floats[UNIT_FIELD_MINRANGEDDAMAGE] = f();
    else if (key == "max2") d.floats[UNIT_FIELD_MAXRANGEDDAMAGE] = f();
    else if (key == "crit") d.floats[PLAYER_CRIT_PERCENTAGE] = f();
    else if (key == "critr") d.floats[PLAYER_RANGED_CRIT_PERCENTAGE] = f();
    else if (key == "dodge") d.floats[PLAYER_DODGE_PERCENTAGE] = f();
    else if (key == "parry") d.floats[PLAYER_PARRY_PERCENTAGE] = f();
    else if (key == "block") d.floats[PLAYER_BLOCK_PERCENTAGE] = f();
    else if (key == "armor") d.armor = int32(std::stol(v));
    else if (key == "xflags") d.extra_flags = u();
    else if (key == "school") d.school_mask = u();
    else if (key == "ctype") d.creature_type = u();
    else if (key == "cmask") d.class_mask = u();
    else if (key == "at0") d.attack_time[0] = u();
    else if (key == "at1") d.attack_time[1] = u();
    else if (key == "at2") d.attack_time[2] = u();
    else if (key == "pct0") d.total_pct[0] = f();
    else if (key == "pct1") d.total_pct[1] = f();
    else if (key == "pct2") d.total_pct[2] = f();
    else if (key == "sbv") d.shield_block_value = u();
    else if (key == "immune") d.immune_mask = u();
    else if (key.size() == 4 && key.compare(0, 3, "res") == 0) d.resist[key[3] - '0'] = int32(std::stol(v));
    else if (key == "aura")
    {
        // type:misc:amount:spell
        uint32 type, spell;
        int32 misc, amount;
        std::sscanf(v.c_str(), "%u:%d:%d:%u", &type, &misc, &amount, &spell);
        Aura a;
        a.mod.m_miscvalue = misc;
        a.mod.m_amount = amount;
        a.proto.Id = spell;
        d.auras.emplace_back(type, a);
    }
    else
    {
        std::fprintf(stderr, "melee_kat: unknown key %s\n", key.c_str());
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
        uint32 seed, att;
        in >> seed >> att;
        Unit units[2];
        int side = 0;
        std::string tok;
        while (in >> tok)
        {
            if (tok == "|")
            {
                side = 1;
                continue;
            }
            auto eq = tok.find('=');
            Set(units[side].kat, tok.substr(0, eq), tok.substr(eq + 1));
        }
        units[0].KatFinish();
        units[1].KatFinish();
        Unit& a = units[0];
        Unit& v = units[1];
        WeaponAttackType type = WeaponAttackType(att);
        float miss = a.MeleeMissChanceCalc(&v, type);
        float crit = a.GetUnitCriticalChance(type, &v);
        float dodge = v.GetUnitDodgeChance();
        float parry = v.GetUnitParryChance();
        float block = v.GetUnitBlockChance();
        MTRand rand;
        rand.seed(seed);
        katRand = &rand;
        CalcDamageInfo info;
        a.CalculateMeleeDamage(&v, 0, &info, type);
        std::printf("%u %d %u %u %u %u %d %08x %08x %08x %08x %08x\n", info.HitInfo, int(info.hitOutCome),
                    info.totalDamage, info.TargetState, info.blocked_amount, info.cleanDamage, info.totalResist, Bits(miss), Bits(crit), Bits(dodge),
                    Bits(parry), Bits(block));
    }
}
