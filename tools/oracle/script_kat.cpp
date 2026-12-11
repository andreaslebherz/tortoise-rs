/**
 * @brief L1 proc script parity: runs one reference scripts/spells proc hook (OnProc or OnCheckProc) per case.
 * Input, one case per line: key=value tokens (see script_cases.py). Output per line: the hook result, the
 * Book of Prayer state after the hook (st=), the search radius if a target was looked up (r=), then the casts.
 */

#include "script_ref.inc"

#include <functional>
#include <iostream>
#include <sstream>

std::string katOut;
float katRadius = 0.0f;
uint32 katPowerCost = 0;
SpellMgr sSpellMgr;

int main()
{
    std::map<std::string, std::function<AuraScript*()>> scripts = {
        {"spell_warrior_flurry", [] { return new spell_warrior_flurry(); }},
        {"spell_warrior_blood_drinker", [] { return new spell_warrior_blood_drinker(); }},
        {"spell_warrior_sweeping_strikes", [] { return new spell_warrior_sweeping_strikes(); }},
        {"spell_warrior_retaliation", [] { return new spell_warrior_retaliation(); }},
        {"spell_adrift_strikes", [] { return new spell_adrift_strikes(); }},
        {"spell_priest_inspiration", [] { return new spell_priest_inspiration(); }},
        {"spell_priest_book_of_prayer", [] { return new spell_priest_book_of_prayer(); }},
        {"spell_priest_vampiric_embrace", [] { return new spell_priest_vampiric_embrace(); }},
        {"spell_priest_shadowguard", [] { return new spell_priest_shadowguard(); }},
        {"spell_priest_blessed_recovery", [] { return new spell_priest_blessed_recovery(); }},
        {"spell_priest_elunes_grace", [] { return new spell_priest_elunes_grace(); }},
    };
    std::string line;
    while (std::getline(std::cin, line))
    {
        std::istringstream in(line);
        std::string tok, script, hook, victimState = "none";
        sSpellMgr = SpellMgr();
        katOut.clear();
        katRadius = 0.0f;
        katPowerCost = 0;
        Unit owner, victim, enemy;
        owner.name = 'O';
        victim.name = 'V';
        enemy.name = 'E';
        owner.guid.raw = 1;
        victim.guid.raw = 9;
        enemy.guid.raw = 77;
        bool hasEnemy = false, hasProc = false;
        SpellAuraHolder holder;
        Aura aura;
        aura.holder = &holder;
        SpellEntry proc;
        uint32 flag = 0, ex = 0, damage = 0, state = 0;
        while (in >> tok)
        {
            auto eq = tok.find('=');
            std::string k = tok.substr(0, eq), v = tok.substr(eq + 1);
            auto u = [&] { return uint32(std::stoul(v)); };
            auto i = [&] { return int32(std::stol(v)); };
            if (k == "hook") hook = v;
            else if (k == "script") script = v;
            else if (k == "a_id") holder.proto.Id = u();
            else if (k == "a_trig") holder.proto.EffectTriggerSpell[aura.eff] = u();
            else if (k == "eff") aura.eff = SpellEffectIndex(u());
            else if (k == "atype") aura.mod.m_auraname = u();
            else if (k == "amount") aura.mod.m_amount = i();
            else if (k == "caster") holder.caster.raw = std::stoull(v);
            else if (k == "p_id") { hasProc = true; proc.Id = u(); }
            else if (k == "p_fam") proc.SpellFamilyName = u();
            else if (k == "p_ff") proc.SpellFamilyFlags = std::stoull(v, nullptr, 16);
            else if (k == "p_int") proc.Internal = u();
            else if (k == "flag") flag = u();
            else if (k == "ex") ex = u();
            else if (k == "damage") damage = u();
            else if (k == "state") state = u();
            else if (k == "first") sSpellMgr.first[proc.Id] = u();
            else if (k == "o_maxhp") owner.maxHealth = u();
            else if (k == "o_agi") owner.agility = std::stof(v);
            else if (k == "o_cost") katPowerCost = u();
            else if (k == "o_face") owner.facing = v == "1";
            else if (k == "o_cc") owner.cantReact = v == "1";
            else if (k == "o_aura") owner.auras.insert(u());
            else if (k == "victim") victimState = v;
            else if (k == "v_pct") victim.healthPct = std::stof(v);
            else if (k == "v_armor") victim.armorSeen = u();
            else if (k == "v_aura") victim.auras.insert(u());
            else if (k == "enemy") hasEnemy = v == "1";
            else if (k == "e_pct") enemy.healthPct = std::stof(v);
            else if (k == "e_armor") enemy.armorSeen = u();
            else if (k == "r1" || k == "r2")
            {
                SpellEntry s;
                s.Id = k == "r1" ? 45557 : 45558;
                auto c = v.find(':');
                s.EffectBasePoints[1] = std::stoi(v.substr(0, c));
                s.EffectDieSides[1] = std::stoi(v.substr(c + 1));
                sSpellMgr.spells[s.Id] = s;
            }
        }
        victim.alive = victimState == "alive";
        if (hasEnemy)
            owner.enemy = &enemy;
        Unit* pVictim = victimState == "none" ? nullptr : &victim;
        SpellEntry const* procSpell = hasProc ? &proc : nullptr;
        AuraScript* s = scripts.at(script)();
        if (auto* b = dynamic_cast<spell_priest_book_of_prayer*>(s))
            b->m_previousHealingSpell = state;
        std::string res;
        if (hook == "check")
        {
            auto r = s->OnCheckProc(&owner, pVictim, &holder, procSpell, flag, ex, BASE_ATTACK, false);
            res = !r ? "none" : *r == SPELL_PROC_TRIGGER_OK ? "c_ok" : *r == SPELL_PROC_TRIGGER_FAILED ? "c_failed" : "c_roll";
        }
        else
        {
            auto r = s->OnProc(&owner, pVictim, damage, int32(damage), &aura, procSpell, flag, ex, 0);
            res = !r ? "none" : *r == SPELL_AURA_PROC_OK ? "ok" : *r == SPELL_AURA_PROC_FAILED ? "failed" : "cant";
        }
        if (auto* b = dynamic_cast<spell_priest_book_of_prayer*>(s))
            res += " st=" + std::to_string(b->m_previousHealingSpell);
        if (katRadius != 0.0f)
        {
            std::ostringstream r;
            r << katRadius;
            res += " r=" + r.str();
        }
        std::cout << res << " |" << (katOut.empty() ? " -" : katOut) << "\n";
        delete s;
    }
}
