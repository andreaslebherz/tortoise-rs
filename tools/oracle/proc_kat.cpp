/**
 * @brief L1 proc parity: runs the reference `IsTriggeredAtSpellProcEvent` (and `IsSpellProcEventCanTriggeredBy`) on
 * harness inputs. Input, one case per line of key=value tokens (see `main`). Output per line: trigger check
 * (0 failed, 1 roll failed, 2 ok) and the table check (0/1) with the aura's effective proc flags.
 */

#include "proc_kat_stubs.h"

#include <iostream>
#include <map>
#include <sstream>
#include <string>

MTRand* katRand = nullptr;
SpellMgr sSpellMgr;

int main()
{
    std::string line;
    while (std::getline(std::cin, line))
    {
        std::istringstream in(line);
        std::map<std::string, std::string> k;
        std::string tok;
        while (in >> tok)
        {
            auto eq = tok.find('=');
            k[tok.substr(0, eq)] = tok.substr(eq + 1);
        }
        auto u = [&](char const* key) { return k.count(key) ? uint32(std::stoul(k[key])) : 0u; };
        auto i = [&](char const* key) { return k.count(key) ? int32(std::stol(k[key])) : 0; };
        auto f = [&](char const* key) { return k.count(key) ? std::stof(k[key]) : 0.0f; };
        auto x = [&](char const* key) { return k.count(key) ? std::stoull(k[key], nullptr, 16) : 0ull; };

        SpellAuraHolder holder;
        SpellEntry& s = holder.proto;
        s.Id = u("a_id");
        s.SpellIconID = u("a_icon");
        s.SpellVisual = u("a_vis");
        s.procFlags = u("a_flags");
        s.procChance = u("a_chance");
        s.EquippedItemClass = k.count("a_eqc") ? i("a_eqc") : -1;
        s.EquippedItemSubClassMask = i("a_eqsub");
        s.AttributesEx3 = u("a_ex3");
        s.EffectApplyAuraName[0] = u("a_aura0");

        sSpellMgr.events.clear();
        if (k.count("ev"))
        {
            SpellProcEventEntry e{};
            e.schoolMask = u("e_school");
            e.spellFamilyName = u("e_fam");
            e.procFlags = u("e_flags");
            e.procEx = u("e_ex");
            e.ppmRate = f("e_ppm");
            e.customChance = f("e_chance");
            sSpellMgr.events[s.Id] = e;
        }
        SpellEntry proc;
        SpellEntry const* procSpell = nullptr;
        if (k.count("ps"))
        {
            proc.Id = u("p_id");
            proc.School = u("p_school");
            proc.SpellFamilyName = u("p_fam");
            proc.Mechanic = u("p_mech");
            proc.AttributesEx3 = u("p_ex3");
            proc.Internal = u("p_int");
            procSpell = &proc;
        }
        Unit owner;
        owner.player = u("player");
        owner.m_extraAttacks = u("extra");
        owner.canUseWeapon = !k.count("nouse");
        owner.honorTarget = !k.count("nohonor");
        owner.terrain.outdoors = !k.count("indoors");
        Item items[3];
        for (int slot = 0; slot < 3; ++slot)
        {
            std::string key = "w" + std::to_string(slot);
            owner.attackTime[slot] = k.count("at" + std::to_string(slot)) ? std::stoul(k["at" + std::to_string(slot)]) : 2000;
            if (k.count(key))
            {
                std::sscanf(k[key].c_str(), "%u:%u:%d", &items[slot].proto.Class, &items[slot].proto.SubClass, (int*)&items[slot].broken);
                owner.items[slot] = &items[slot];
            }
        }
        if (k.count("cm"))
        {
            owner.hasChanceMod = true;
            std::sscanf(k["cm"].c_str(), "%d:%d", &owner.chanceFlat, &owner.chancePct);
        }
        owner.guid.raw = 1;
        holder.target = &owner;
        holder.caster.raw = k.count("othercaster") ? 2 : 1;

        uint32 procFlag = u("pflag"), procEx = u("pex");
        WeaponAttackType att = WeaponAttackType(u("att"));
        MTRand rand;
        rand.seed(u("seed"));
        katRand = &rand;
        SpellProcEventEntry const* event = nullptr;
        int r = int(owner.IsTriggeredAtSpellProcEvent(&owner, &holder, procSpell, procFlag, procEx, att, u("victim"), event, u("trig")));
        SpellProcEventEntry const* row = sSpellMgr.GetSpellProcEvent(s.Id);
        uint32 flags = row && row->procFlags ? row->procFlags : s.procFlags;
        int t = SpellMgr::IsSpellProcEventCanTriggeredBy(row, flags, procSpell, procFlag, procEx) ? 1 : 0;
        std::printf("%d %d\n", r, t);
    }
}
