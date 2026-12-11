/**
 * @brief L1 proc handler parity: runs the reference `Unit::HandleTriggers` with the `AuraProcHandler` table on
 * one triggered aura holder. Input, one case per line: key=value tokens (see trigger_cases.py). Output per line:
 * the actions in call order (cast, custom, cd, remove, removecaster, unstack, rage, damage, addcur, despawn) and
 * the charge drop flag.
 */

#include "trigger_kat_stubs.h"

#include <iostream>
#include <sstream>

MTRand* katRand = nullptr;
std::string katOut;
SpellMgr sSpellMgr;
Log sLog;
Aura katMageArmor;

int main()
{
    static SpellAuraHolder mageArmor;
    mageArmor.proto.SpellFamilyName = SPELLFAMILY_MAGE;
    mageArmor.proto.SpellFamilyFlags = uint64(1) << CF_MAGE_MAGE_ARMOR;
    katMageArmor.holder = &mageArmor;
    std::string line;
    while (std::getline(std::cin, line))
    {
        std::istringstream in(line);
        std::string tok;
        sSpellMgr = SpellMgr();
        katOut.clear();
        Unit owner, other;
        other.name = 'V';
        SpellAuraHolder holder;
        Aura auras[MAX_EFFECT_INDEX];
        SpellEntry proc;
        bool hasProc = false;
        SpellProcEventEntry event{};
        bool hasEvent = false;
        uint32 seed = 0, flag = 0, ex = 0, amount = 0;
        int32 orig = 0;
        std::string victim = "other";
        SpellEntry& a = holder.proto;
        while (in >> tok)
        {
            auto eq = tok.find('=');
            std::string k = tok.substr(0, eq), v = tok.substr(eq + 1);
            auto u = [&]() { return uint32(std::stoul(v)); };
            auto i = [&]() { return int32(std::stol(v)); };
            auto hex = [&]() { return uint64(std::stoull(v, nullptr, 16)); };
            auto b = [&]() { return v == "1"; };
            int idx = k.back() - '0';
            if (k == "seed") seed = u();
            else if (k == "a_id") a.Id = u();
            else if (k == "a_fam") a.SpellFamilyName = u();
            else if (k == "a_ff") a.SpellFamilyFlags = hex();
            else if (k == "a_icon") a.SpellIconID = u();
            else if (k == "a_vis") a.SpellVisual = u();
            else if (k == "a_attr") a.Attributes = u();
            else if (k == "a_tas") a.TargetAuraState = u();
            else if (k == "a_bp0") a.EffectBasePoints[0] = i();
            else if (k.compare(0, 6, "a_trig") == 0) a.EffectTriggerSpell[idx] = u();
            else if (k.compare(0, 4, "a_ii") == 0) a.EffectItemType[idx] = u();
            else if (k == "charges") holder.charges = u();
            else if (k == "caster") holder.caster.raw = u();
            else if (k == "item") holder.castItem.raw = u(), owner.item.guid = u();
            else if (k.compare(0, 4, "aura") == 0)
            {
                Aura& x = auras[idx];
                std::sscanf(v.c_str(), "%u:%d:%d", &x.mod.m_auraname, &x.mod.m_amount, &x.mod.m_miscvalue);
                x.effIndex = SpellEffectIndex(idx);
                x.holder = &holder;
                holder.auras[idx] = &x;
            }
            else if (k == "ev")
            {
                unsigned long long m0, m1, m2;
                std::sscanf(v.c_str(), "%u:%x:%llx:%llx:%llx:%u", &event.schoolMask, &event.procEx, &m0, &m1, &m2, &event.cooldown);
                event.spellFamilyMask[0] = m0, event.spellFamilyMask[1] = m1, event.spellFamilyMask[2] = m2;
                hasEvent = true;
            }
            else if (k.compare(0, 6, "affect") == 0) sSpellMgr.affect[(a.Id << 8) + idx] = hex();
            else if (k == "p_id") proc.Id = u(), hasProc = true;
            else if (k == "p_school") proc.School = u();
            else if (k == "p_fam") proc.SpellFamilyName = u();
            else if (k == "p_ff") proc.SpellFamilyFlags = hex();
            else if (k == "p_mech") proc.Mechanic = u();
            else if (k == "p_dc") proc.DmgClass = u();
            else if (k == "p_mana") proc.manaCost = u();
            else if (k == "p_manapct") proc.ManaCostPercentage = u();
            else if (k == "p_int") proc.Internal = u();
            else if (k == "p_e0") proc.Effect[0] = u();
            else if (k == "p_ct") proc.katCastTime = u();
            else if (k == "p_co0") proc.EffectBonusCoefficient[0] = std::stof(v);
            else if (k == "spell")
            {
                SpellEntry s;
                uint32 neg;
                std::sscanf(v.c_str(), "%u:%u", &s.Id, &neg);
                s.Attributes = neg ? SPELL_ATTR_NEGATIVE : 0;
                sSpellMgr.spells[s.Id] = s;
            }
            else if (k == "flag") flag = u();
            else if (k == "ex") ex = u();
            else if (k == "amount") amount = u();
            else if (k == "orig") orig = i();
            else if (k == "o_player") owner.player = b();
            else if (k == "o_creature") owner.creature = b();
            else if (k == "o_alive") owner.alive = b();
            else if (k == "o_level") owner.level = u();
            else if (k == "o_rage") owner.rage = b();
            else if (k == "o_casting") owner.casting = b();
            else if (k == "o_maxhp") owner.maxHealth = u();
            else if (k == "o_armor") owner.mageArmor = b();
            else if (k == "victim") victim = v;
            else if (k == "v_alive") other.alive = b();
            else if (k == "hl20") other.auraState = owner.auraState = b() ? 2 : 0;
            else if (k == "cd") owner.cooldowns.insert(u());
            else
            {
                std::fprintf(stderr, "trigger_kat: unknown key %s\n", k.c_str());
                return 1;
            }
        }
        sSpellMgr.spells[a.Id] = a;
        if (hasEvent)
            sSpellMgr.events[a.Id] = event;
        holder.target = &owner;
        Unit* target = victim == "none" ? nullptr : victim == "self" ? &owner : &other;
        MTRand rand;
        rand.seed(seed);
        katRand = &rand;
        ProcTriggeredList list;
        list.push_back(ProcTriggeredData(hasEvent ? &sSpellMgr.events[a.Id] : nullptr, &holder, target, flag));
        uint32 before = holder.charges;
        owner.HandleTriggers(target, ex, amount, orig, hasProc ? &proc : nullptr, list);
        std::printf("%s | %d\n", katOut.empty() ? " -" : katOut.c_str(), holder.charges != before ? 1 : 0);
    }
}
