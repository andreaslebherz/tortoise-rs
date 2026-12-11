/**
 * @brief L1 proc script parity: runs one reference scripts/spells proc hook (OnProc or OnCheckProc) per case,
 * once per step (steps= game time:ms:cast serial:cast spell; per-owner script memory carries over).
 * Input, one case per line: key=value tokens (see script_cases.py). Output per line, steps joined by " ;;":
 * the hook result, the Book of Prayer state after the hook (st=), the search radius if a target was looked up
 * (r=), then the casts and other world changes.
 */

#include "script_ref.inc"

#include <functional>
#include <iostream>
#include <sstream>

std::string katOut;
float katRadius = 0.0f;
uint32 katPowerCost = 0;
SpellMgr sSpellMgr;
MTRand* katRand = nullptr;
uint32 katMs = 0;
time_t katGameTime = 0;
World sWorld;
float katChanceMod = 0.0f;
Unit* katAuraCaster = nullptr;
uint64 katOwnerGuid = 0;
int32 katDuration = 0;
uint32 katSlamCast = 0;
int32 katGhostWolf = 0;

/** @brief The owner's aura of this holder with that effect index. */
Aura* SpellAuraHolder::GetAuraByEffectIndex(SpellEffectIndex eff) const
{
    for (Aura* a : katAuraTarget->auraList)
        if (a->holder == this && a->eff == eff)
            return a;
    return nullptr;
}
int32 katSpellPower = 0;
int32 katSpellPowerShadow = 0;
bool katShadowSet = false;
int32 katChargesMod = 0;
std::string katSpells;
uint32 katAbsorb = 0;
int32 katResist = 0;
std::string katDamageLog;
bool katAttackable = false;
uint32 katBaseCost = 0;
bool katNear = false;
Unit* katAuraTarget = nullptr;

char katName(ObjectGuid g)
{
    return g.raw == katOwnerGuid ? 'O' : g.raw == 9 ? 'V' : g.raw == 5 ? 'C' : 'X';
}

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
        {"spell_mage_magic_absorption", [] { return new spell_mage_magic_absorption(); }},
        {"spell_mage_master_of_elements", [] { return new spell_mage_master_of_elements(); }},
        {"spell_mage_ignite", [] { return new spell_mage_ignite(); }},
        {"spell_mage_combustion", [] { return new spell_mage_combustion(); }},
        {"spell_mage_resonance_cascade", [] { return new spell_mage_resonance_cascade(); }},
        {"spell_mage_arcane_instability", [] { return new spell_mage_arcane_instability(); }},
        {"spell_mage_improved_blizzard", [] { return new spell_mage_improved_blizzard(); }},
        {"spell_mage_icicles_root", [] { return new spell_mage_icicles_root(); }},
        {"spell_mage_flash_freeze", [] { return new spell_mage_flash_freeze(); }},
        {"spell_rogue_blade_flurry", [] { return new spell_rogue_blade_flurry(); }},
        {"spell_rogue_clean_escape", [] { return new spell_rogue_clean_escape(); }},
        {"spell_rogue_honor_among_thieves", [] { return new spell_rogue_honor_among_thieves(); }},
        {"spell_rogue_improved_ambush", [] { return new spell_rogue_improved_ambush(); }},
        {"spell_rogue_setup", [] { return new spell_rogue_setup(); }},
        {"spell_druid_aessinas_bloom", [] { return new spell_druid_aessinas_bloom(); }},
        {"spell_paladin_blessed_strikes", [] { return new spell_paladin_blessed_strikes(); }},
        {"spell_paladin_conviction_seals", [] { return new spell_paladin_conviction_seals(); }},
        {"spell_paladin_daybreak_proc", [] { return new spell_paladin_daybreak_proc(); }},
        {"spell_paladin_eye_for_an_eye", [] { return new spell_paladin_eye_for_an_eye(); }},
        {"spell_paladin_illumination", [] { return new spell_paladin_illumination(); }},
        {"spell_paladin_improved_lay_on_hands", [] { return new spell_paladin_improved_lay_on_hands(); }},
        {"spell_paladin_judgement_of_light_wisdom", [] { return new spell_paladin_judgement_of_light_wisdom(); }},
        {"spell_paladin_repent", [] { return new spell_paladin_repent(); }},
        {"spell_paladin_repentance_passive", [] { return new spell_paladin_repentance_passive(); }},
        {"spell_paladin_righteous_defense", [] { return new spell_paladin_righteous_defense(); }},
        {"spell_paladin_sanctified_command", [] { return new spell_paladin_sanctified_command(); }},
        {"spell_paladin_seal_of_righteousness", [] { return new spell_paladin_seal_of_righteousness(); }},
        {"spell_paladin_shield_specialization", [] { return new spell_paladin_shield_specialization(); }},
        {"spell_shaman_earth_shield", [] { return new spell_shaman_earth_shield(); }},
        {"spell_shaman_elemental_focus", [] { return new spell_shaman_elemental_focus(); }},
        {"spell_shaman_lightning_shield", [] { return new spell_shaman_lightning_shield(); }},
        {"spell_shaman_lightning_speed", [] { return new spell_shaman_lightning_speed(); }},
        {"spell_shaman_stormstrike", [] { return new spell_shaman_stormstrike(); }},
        {"spell_shaman_tidal_surge", [] { return new spell_shaman_tidal_surge(); }},
        {"spell_shaman_water_shield", [] { return new spell_shaman_water_shield(); }},
        {"spell_shaman_call_of_earth", [] { return new spell_shaman_call_of_earth(); }},
        {"spell_shaman_elemental_weapons", [] { return new spell_shaman_elemental_weapons(); }},
        {"spell_shaman_undertow", [] { return new spell_shaman_undertow(); }},
        {"spell_warlock_cheat_death", [] { return new spell_warlock_cheat_death(); }},
        {"spell_warlock_consequences", [] { return new spell_warlock_consequences(); }},
        {"spell_warlock_felstone", [] { return new spell_warlock_felstone(); }},
        {"spell_warlock_pyroclasm", [] { return new spell_warlock_pyroclasm(); }},
        {"spell_warlock_shadow_vulnerability", [] { return new spell_warlock_shadow_vulnerability(); }},
        {"spell_warlock_unleashed_potential", [] { return new spell_warlock_unleashed_potential(); }},
        {"spell_freezing_cold_passive", [] { return new spell_freezing_cold_passive(); }},
        {"spell_vampirism", [] { return new spell_vampirism(); }},
        {"spell_druid_efflorescence", [] { return new spell_druid_efflorescence(); }},
        {"spell_druid_moonclaw", [] { return new spell_druid_moonclaw(); }},
        {"spell_hunter_eyes_of_the_beast", [] { return new spell_hunter_eyes_of_the_beast(); }},
        {"spell_item_endless_bond_target", [] { return new spell_item_endless_bond_target(); }},
        {"spell_discombobulate", [] { return new spell_discombobulate(); }},
        {"spell_mage_icicles", [] { return new spell_mage_icicles_aura(); }},
        {"spell_shaman_improved_water_shield", [] { return new spell_shaman_improved_water_shield(); }},
        {"spell_shaman_ghost_wolf_speed", [] { return new spell_shaman_ghost_wolf_speed(); }},
        {"spell_mage_arcane_rupture_buff", [] { return new spell_mage_arcane_rupture_buff(); }},
        {"spell_mage_magic_attunement", [] { return new spell_mage_magic_attunement(); }},
        {"spell_paladin_improved_devotion_aura", [] { return new spell_paladin_improved_devotion_aura(); }},
        {"spell_mage_arcane_meditation", [] { return new spell_mage_arcane_meditation(); }},
        {"spell_mage_arcane_power", [] { return new spell_mage_arcane_power(); }},
        {"spell_warlock_drain_soul", [] { return new spell_warlock_drain_soul(); }},
        {"spell_druid_frenzied_regeneration", [] { return new spell_druid_frenzied_regeneration(); }},
        {"spell_priest_power_word_shield", [] { return new spell_priest_power_word_shield_aura(); }},
        {"spell_spell_momentum_passive", [] { return new spell_spell_momentum_passive(); }},
        {"spell_shaman_mana_tide", [] { return new spell_shaman_mana_tide(); }},
        {"spell_item_earthshatterer_t3_aura", [] { return new spell_item_earthshatterer_t3_aura(); }},
        {"spell_warlock_curse_of_doom", [] { return new spell_warlock_curse_of_doom(); }},
        {"spell_mage_amplify_dampen_magic_aura", [] { return new spell_mage_amplify_dampen_magic_aura(); }},
        {"spell_shaman_calming_river", [] { return new spell_shaman_calming_river(); }},
        {"spell_rogue_exploit_vulnerability", [] { return new spell_rogue_exploit_vulnerability(); }},
        {"spell_rogue_rupture", [] { return new spell_rogue_rupture_aura(); }},
        {"spell_rogue_cloaked_in_shadows", [] { return new spell_rogue_cloaked_in_shadows(); }},
        {"spell_warlock_rapid_deterioration", [] { return new spell_warlock_rapid_deterioration(); }},
        {"spell_warlock_unleashed_potential_effect", [] { return new spell_warlock_unleashed_potential_effect(); }},
        {"spell_druid_tree_of_life_aura", [] { return new spell_druid_tree_of_life_aura(); }},
        {"spell_paladin_vengeance", [] { return new spell_paladin_vengeance(); }},
        {"spell_shaman_stoneskin", [] { return new spell_shaman_stoneskin(); }},
        {"spell_shaman_earthen_bulwark", [] { return new spell_shaman_earthen_bulwark(); }},
        {"spell_item_gnomish_death_ray_periodic", [] { return new spell_item_gnomish_death_ray_periodic(); }},
        {"spell_shadowmeld", [] { return new spell_shadowmeld(); }},
        {"spell_dust_of_disappearance", [] { return new spell_dust_of_disappearance(); }},
        {"spell_wisdom_of_the_makaru", [] { return new spell_wisdom_of_the_makaru(); }},
        {"spell_frostfire", [] { return new spell_frostfire(); }},
        {"spell_turtle_taming_quest_credit", [] { return new spell_turtle_taming_quest_credit(); }},
        {"spell_item_impending_doom", [] { return new spell_item_impending_doom(); }},
        {"spell_item_whispers_of_aln", [] { return new spell_item_whispers_of_aln(); }},
        {"spell_item_bonus_healing", [] { return new spell_item_bonus_healing(); }},
        {"spell_item_corrupted_healing", [] { return new spell_item_corrupted_healing(); }},
        {"spell_item_dreamwalker_healing_touch", [] { return new spell_item_dreamwalker_healing_touch(); }},
        {"spell_item_dreamwalker_regrowth", [] { return new spell_item_dreamwalker_regrowth(); }},
        {"spell_item_dreamwalker_rejuvenation", [] { return new spell_item_dreamwalker_rejuvenation(); }},
        {"spell_item_greater_heal_t3", [] { return new spell_item_greater_heal_t3(); }},
        {"spell_item_healing_touch_refund", [] { return new spell_item_healing_touch_refund(); }},
        {"spell_item_holy_power", [] { return new spell_item_holy_power(); }},
        {"spell_item_lesser_healing_wave_relic", [] { return new spell_item_lesser_healing_wave_relic(); }},
        {"spell_item_mana_surge", [] { return new spell_item_mana_surge(); }},
        {"spell_item_oracle_healing_bonus", [] { return new spell_item_oracle_healing_bonus(); }},
        {"spell_item_persistent_shield", [] { return new spell_item_persistent_shield(); }},
        {"spell_item_ten_storms_lightning_shield", [] { return new spell_item_ten_storms_lightning_shield(); }},
        {"spell_item_totemic_power", [] { return new spell_item_totemic_power(); }},
        {"spell_item_trifang_shredders", [] { return new spell_item_trifang_shredders(); }},
        {"spell_item_unrelenting_strikes", [] { return new spell_item_unrelenting_strikes(); }},
        {"spell_item_vial_of_potent_venoms", [] { return new spell_item_vial_of_potent_venoms(); }},
        {"spell_item_wild_regeneration", [] { return new spell_item_wild_regeneration(); }},
        {"spell_loop_of_infused_renewal", [] { return new spell_loop_of_infused_renewal(); }},
        {"spell_hunter_coordinated_assault", [] { return new spell_hunter_coordinated_assault(); }},
        {"spell_hunter_experimental_ammunition", [] { return new spell_hunter_experimental_ammunition(); }},
        {"spell_hunter_improved_mend_pet", [] { return new spell_hunter_improved_mend_pet(); }},
        {"spell_hunter_improved_primal_aspects", [] { return new spell_hunter_improved_primal_aspects(); }},
        {"spell_hunter_lock_and_load", [] { return new spell_hunter_lock_and_load(); }},
        {"spell_hunter_piercing_shots", [] { return new spell_hunter_piercing_shots(); }},
        {"spell_hunter_swift_aspects", [] { return new spell_hunter_swift_aspects(); }},
        {"spell_druid_balance_of_all_things", [] { return new spell_druid_balance_of_all_things(); }},
        {"spell_druid_carnage", [] { return new spell_druid_carnage(); }},
        {"spell_druid_cenarion_blessing", [] { return new spell_druid_cenarion_blessing(); }},
        {"spell_druid_eclipse", [] { return new spell_druid_eclipse(); }},
        {"spell_druid_primal_fury", [] { return new spell_druid_primal_fury(); }},
        {"spell_druid_thorns_explosion", [] { return new spell_druid_thorns_explosion(); }},
    };
    uint64 caseNo = 0;
    std::string line;
    while (std::getline(std::cin, line))
    {
        std::istringstream in(line);
        std::string tok, script, hook, pkind, keys_famount = "0", victimState = "none";
        sSpellMgr.first.clear();
        int32 talBp0 = 0, talBp1 = 0;
        sSpellMgr = SpellMgr();
        katOut.clear();
        katRadius = 0.0f;
        katDuration = 0;
        katSpellPower = 0;
        katSpellPowerShadow = 0;
        katShadowSet = false;
        int32 valueIn = 0, absorbIn = 0, remainingIn = 0;
        katChargesMod = 0;
        katSpells.clear();
        katAbsorb = 0;
        katResist = 0;
        katAttackable = false;
        katBaseCost = 0;
        katNear = false;
        katPowerCost = 0;
        Unit owner, victim, enemy, third;
        third.name = 'C';
        third.guid.raw = 5;
        bool thirdExists = false;
        bool applyHook = false;
        uint32 cooldown = 0;
        bool isVictim = false;
        katChanceMod = 0.0f;
        owner.name = 'O';
        victim.name = 'V';
        enemy.name = 'E';
        // Static per-owner script memory (Resonance Cascade) starts empty for each case's owner.
        owner.guid.raw = 1000 + ++caseNo;
        owner.isPlayer = true;
        katOwnerGuid = owner.guid.raw;
        Unit pet, charm;
        pet.name = 'P';
        pet.guid.raw = 11;
        pet.isCreature = true;
        charm.name = 'M';
        charm.guid.raw = 12;
        charm.isCreature = true;
        Item mainhand;
        Item offhand;
        Unit lowFriend;
        lowFriend.name = 'F';
        std::deque<SpellAuraHolder> listHolders;
        std::deque<Aura> listAuras;
        victim.guid.raw = 9;
        enemy.guid.raw = 77;
        bool hasEnemy = false, hasProc = false;
        SpellAuraHolder holder;
        Aura aura;
        aura.holder = &holder;
        SpellEntry proc;
        uint32 flag = 0, ex = 0, damage = 0, seed = 1;
        uint64 state = 0;
        bool smod = false;
        float regenBase = 0.0f, regenMp5 = 0.0f;
        uint64 smask = 0;
        WeaponAttackType att = BASE_ATTACK;
        std::string steps = "0:0:0:0";
        SpellAuraHolder igniteHolder;
        Aura igniteAura;
        igniteAura.holder = &igniteHolder;
        igniteHolder.proto.Id = 12654;
        int32 absorbed = 0;
        while (in >> tok)
        {
            auto eq = tok.find('=');
            std::string k = tok.substr(0, eq), v = tok.substr(eq + 1);
            auto u = [&] { return uint32(std::stoul(v)); };
            auto i = [&] { return int32(std::stol(v)); };
            if (k == "hook") hook = v;
            else if (k == "pkind") pkind = v;
            else if (k == "famount") keys_famount = v;
            else if (k == "pinit") aura.positive = std::stoi(v);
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
            else if (k == "p_school") proc.School = u();
            else if (k == "p_mana") proc.manaCost = u();
            else if (k == "a_mana") holder.proto.manaCost = u();
            else if (k == "iabs") aura.initialAbsorb = i();
            else if (k == "tal_bp")
            {
                // Base points of the talent holders found by GetAura (tokens carry no effect values).
                talBp0 = std::stoi(v.substr(0, v.find(':')));
                talBp1 = std::stoi(v.substr(v.find(':') + 1));
            }
            else if (k == "p_manapct") proc.ManaCostPercentage = u();
            else if (k == "p_vis") proc.SpellVisual = u();
            else if (k == "p_mech") proc.Mechanic = u();
            else if (k == "p_emech")
            {
                std::istringstream m(v);
                std::string x;
                for (int e = 0; e < 3 && std::getline(m, x, ':'); ++e)
                    proc.EffectMechanic[e] = std::stoul(x);
            }
            else if (k == "misc") aura.mod.m_miscvalue = i();
            else if (k == "cooldown") cooldown = u();
            else if (k == "combo") owner.combo = u();
            else if (k == "att") att = WeaponAttackType(u());
            else if (k == "dur") katDuration = i();
            else if (k == "spower") katSpellPower = i();
            else if (k == "spshadow") { katSpellPowerShadow = i(); katShadowSet = true; }
            else if (k == "value") valueIn = i();
            else if (k == "absorb") absorbIn = i();
            else if (k == "remaining") remainingIn = i();
            else if (k == "added") holder.addedBySpell = v == "1";
            else if (k == "a_an")
            {
                auto c = v.find(':');
                holder.proto.EffectApplyAuraName[std::stoul(v.substr(0, c))] = std::stoul(v.substr(c + 1));
            }
            else if (k == "o_ap" || k == "v_ap") (k[0] == 'o' ? owner : victim).attackPower = std::stof(v);
            else if (k == "o_apvs" || k == "v_apvs") (k[0] == 'o' ? owner : victim).apVersus = i();
            else if (k == "o_spirit" || k == "v_spirit") (k[0] == 'o' ? owner : victim).spirit = std::stof(v);
            else if (k == "o_cs" || k == "v_cs") (k[0] == 'o' ? owner : victim).castSpeed = std::stof(v);
            else if (k == "o_ctmask") owner.creatureTypeMask = u();
            else if (k == "v_combo") victim.combo = u();
            else if (k == "v_maxhp") victim.maxHealth = u();
            else if (k == "t1spell")
            {
                std::istringstream f(v);
                std::string x;
                std::getline(f, x, ':');
                SpellEntry& t = sSpellMgr.spells[std::stoul(x)];
                t.Id = std::stoul(x);
                std::getline(f, x, ':'); t.EffectBasePoints[1] = std::stoi(x);
                std::getline(f, x, ':'); t.EffectBaseDice[1] = std::stoul(x);
            }
            else if (k == "o_basecost") katBaseCost = u();
            else if (k == "o_hp") owner.health = u();
            else if (k == "v_ptype") victim.powerType = u();
            else if (k == "v_class") victim.cls = uint8(u());
            else if (k == "o_xmute") owner.extraMute = v == "1";
            else if (k == "spells") katSpells = "," + v + ",";
            else if (k == "apply") applyHook = v == "1";
            else if (k == "rmode") holder.removeMode = AuraRemoveMode(u());
            else if (k == "a_dur") holder.duration = i();
            else if (k == "period") aura.mod.periodictime = u();
            else if (k == "sib")
            {
                // Another aura of the hook's own holder (GetAuraByEffectIndex), effect 0: type:amount.
                listAuras.emplace_back();
                Aura& a = listAuras.back();
                a.holder = &holder;
                a.mod.m_auraname = std::stoul(v.substr(0, v.find(':')));
                a.mod.m_amount = std::stoi(v.substr(v.find(':') + 1));
                owner.auraList.push_back(&a);
            }
            else if (k == "a_stack") holder.stack = u();
            else if (k == "absorb_resist")
            {
                auto c = v.find(':');
                katAbsorb = std::stoul(v.substr(0, c));
                katResist = std::stoi(v.substr(c + 1));
            }
            else if (k == "a_misc") holder.proto.EffectMiscValue[0] = holder.proto.EffectMiscValue[1] = holder.proto.EffectMiscValue[2] = i();
            else if (k == "p_e1") proc.Effect[1] = u();
            else if (k == "pet" || k == "charm")
            {
                Unit& d = k == "pet" ? pet : charm;
                auto c = v.find(':');
                d.info.type = std::stoul(v.substr(0, c));
                d.alive = v.substr(c + 1) == "1";
                (k == "pet" ? owner.pet : owner.charm) = &d;
            }
            else if (k == "charges_mod") katChargesMod = i();
            else if (k == "attackable") katAttackable = v == "1";
            else if (k == "p_pos") proc.positive = v == "1";
            else if (k == "mh_ench")
            {
                mainhand.tempEnchant = u();
                owner.mainhand = &mainhand;
            }
            else if (k == "oh")
            {
                std::istringstream f(v);
                std::string x;
                std::getline(f, x, ':'); offhand.proto.Class = std::stoul(x);
                std::getline(f, x, ':'); offhand.proto.SubClass = std::stoul(x);
                std::getline(f, x, ':'); offhand.tempEnchant = std::stoul(x);
                owner.offhand = &offhand;
            }
            else if (k == "near") katNear = v == "1";
            else if (k == "v_player") victim.isPlayer = v == "1";
            else if (k == "p_icon") proc.SpellIconID = u();
            else if (k == "p_cat") proc.Category = u();
            else if (k == "p_dc") proc.DmgClass = u();
            else if (k == "a_bp2") holder.proto.EffectBasePoints[2] = i();
            else if (k == "a_dice2") holder.proto.EffectBaseDice[2] = u();
            else if (k == "a_school") holder.proto.School = u();
            else if (k == "a_fam") holder.proto.SpellFamilyName = u();
            else if (k == "a_ff") holder.proto.SpellFamilyFlags = std::stoull(v, nullptr, 16);
            else if (k == "mh")
            {
                auto c = v.find(':');
                mainhand.proto.Delay = std::stoul(v.substr(0, c));
                mainhand.oneHanded = v.substr(c + 1) == "1";
                owner.mainhand = &mainhand;
            }
            else if (k == "cdspell")
            {
                std::istringstream f(v);
                std::string x;
                SpellEntry t;
                std::getline(f, x, ':'); t.Id = std::stoul(x);
                std::getline(f, x, ':'); t.SpellFamilyName = std::stoul(x);
                std::getline(f, x, ':'); t.SpellFamilyFlags = std::stoull(x, nullptr, 16);
                sSpellMgr.spells[t.Id] = t;
                owner.cooldowns.insert(t.Id);
            }
            else if (k == "form") owner.form = u();
            else if (k == "crit") owner.crit = std::stof(v);
            else if (k == "friend") owner.lowestFriend = v == "1" ? &lowFriend : nullptr;
            else if (k == "a_bp0") holder.proto.EffectBasePoints[0] = i();
            else if (k == "a_dice0") holder.proto.EffectBaseDice[0] = u();
            else if (k == "a_bp1") holder.proto.EffectBasePoints[1] = i();
            else if (k == "a_dice1") holder.proto.EffectBaseDice[1] = u();
            else if (k == "tspell")
            {
                std::istringstream f(v);
                std::string x;
                SpellEntry t;
                std::getline(f, x, ':'); t.Id = std::stoul(x);
                std::getline(f, x, ':'); t.EffectBasePoints[0] = std::stoi(x);
                std::getline(f, x, ':'); t.EffectBaseDice[0] = std::stoul(x);
                if (std::getline(f, x, ':'))
                    t.EffectAmplitude[0] = std::stoul(x);
                if (std::getline(f, x, ':'))
                    t.manaCost = std::stoul(x);
                sSpellMgr.spells[t.Id] = t;
            }
            else if (k == "aura")
            {
                std::istringstream f(v);
                std::vector<std::string> x;
                std::string y;
                while (std::getline(f, y, ':'))
                    x.push_back(y);
                listHolders.emplace_back();
                SpellAuraHolder& h = listHolders.back();
                h.targetName = x[0][0];
                h.proto.Id = std::stoul(x[1]);
                h.proto.SpellFamilyName = std::stoul(x[2]);
                h.proto.SpellFamilyFlags = std::stoull(x[3], nullptr, 16);
                h.proto.SpellIconID = std::stoul(x[4]);
                char c = x[5][0];
                h.caster.raw = c == 'O' ? owner.guid.raw : c == 'V' ? 9 : c == 'C' ? 5 : 3;
                h.stack = std::stoul(x[9]);
                if (x.size() > 10)
                    h.charges = std::stoul(x[10]);
                if (x.size() > 11)
                    h.proto.procCharges = std::stoul(x[11]);
                listAuras.emplace_back();
                Aura& a = listAuras.back();
                a.holder = &h;
                a.mod.m_auraname = std::stoul(x[6]);
                a.mod.m_amount = std::stoi(x[7]);
                a.mod.m_miscvalue = std::stoi(x[8]);
                if (x.size() > 12)
                    a.eff = SpellEffectIndex(std::stoul(x[12]));
                (x[0][0] == 'O' ? owner : x[0][0] == 'C' ? third : victim).auraList.push_back(&a);
            }
            else if (k == "is_victim") isVictim = v == "1";
            else if (k == "a_chance") holder.proto.procChance = u();
            else if (k == "chance_mod") katChanceMod = std::stof(v);
            else if (k == "p_e0") proc.Effect[0] = u();
            else if (k == "c_exists") thirdExists = v == "1";
            else if (k == "c_alive") third.alive = v == "1";
            else if (k == "cd")
            {
                auto c = v.find(':');
                char who = v[0];
                uint32 id = std::stoul(v.substr(c + 1));
                (who == 'O' ? owner : who == 'V' ? victim : third).cooldowns.insert(id);
            }
            else if (k == "charges") holder.charges = u();
            else if (k == "gw") katGhostWolf = i();
            else if (k == "base") regenBase = std::stof(v);
            else if (k == "mp5") regenMp5 = std::stof(v);
            else if (k == "smask") { smod = true; smask = std::stoull(v, nullptr, 16); }
            else if (k == "slam" && v != "none")
            {
                katSlamCast = u();
                SpellEntry slam;
                slam.Id = 1464;
                sSpellMgr.spells[1464] = slam;
            }
            else if (k == "seed") seed = u();
            else if (k == "steps") steps = v;
            else if (k == "absorbed") absorbed = i();
            else if (k == "o_player") owner.isPlayer = v == "1";
            else if (k == "o_alive") owner.alive = v == "1";
            else if (k == "o_moving") owner.moving = v == "1";
            else if (k == "o_ptype") owner.powerType = u();
            else if (k == "o_power") owner.power = u();
            else if (k == "o_maxpower") owner.maxPower = u();
            else if (k == "o_cmana") owner.createMana = u();
            else if (k == "o_chp") owner.createHealth = u();
            else if (k == "v_creature") victim.isCreature = v == "1";
            else if (k == "v_immune") victim.info.mechanic_immune_mask = u();
            else if (k == "v_ign")
            {
                auto c = v.find(':');
                igniteHolder.stack = std::stoul(v.substr(0, c));
                igniteAura.mod.m_amount = std::stoi(v.substr(c + 1));
                victim.ignite = &igniteAura;
            }
            else if (k == "flag") flag = u();
            else if (k == "ex") ex = u();
            else if (k == "damage") damage = u();
            else if (k == "state") state = std::stoull(v);
            else if (k == "first") sSpellMgr.first[proc.Id] = u();
            else if (k == "chain")
            {
                std::istringstream f(v);
                std::string y;
                while (std::getline(f, y, ','))
                    sSpellMgr.first[std::stoul(y.substr(0, y.find(':')))] = std::stoul(y.substr(y.find(':') + 1));
            }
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
        for (SpellAuraHolder& h : listHolders)
            if (h.proto.Id == 45560)
            {
                h.proto.EffectBasePoints[0] = talBp0;
                h.proto.EffectBasePoints[1] = talBp1;
            }
        katAuraCaster = holder.caster.raw == 1 ? &owner : holder.caster.raw == 9 ? pVictim : holder.caster.raw == 5 && thirdExists ? &third : nullptr;
        AuraScript* s = scripts.at(script)();
        if (auto* b = dynamic_cast<spell_priest_book_of_prayer*>(s))
            b->m_previousHealingSpell = state;
        if (auto* e = dynamic_cast<spell_hunter_experimental_ammunition*>(s))
            if (state)
                e->m_nextState = state;
        if (auto* r = dynamic_cast<spell_paladin_repent*>(s))
            r->m_lastProcTime = state;
        if (auto* w = dynamic_cast<spell_item_whispers_of_aln*>(s))
        {
            w->m_accumulatedDamage = int32(uint32(state));
            w->m_released = (state >> 32) & 1;
        }
        SpellModifier ownMod(SpellModOp(aura.mod.m_miscvalue), SpellModType(aura.mod.m_auraname), aura.mod.m_amount, holder.proto.Id, smask);
        if (smod)
            aura.spellMod = &ownMod;
        if (auto* f = dynamic_cast<spell_warrior_flurry*>(s); f && state)
            f->m_slamCastTimeMod = new SpellModifier(SPELLMOD_CASTING_TIME, SPELLMOD_FLAT, -int32(state), holder.proto.Id, UI64LIT(1) << CF_WARRIOR_SLAM);
        katAuraTarget = &owner;
        MTRand rand(seed);
        katRand = &rand;
        std::map<uint64, Spell> casts;
        SpellEntry otherSpell;
        std::istringstream stepIn(steps);
        std::string step, line;
        while (std::getline(stepIn, step, ','))
        {
            katOut.clear();
            katRadius = 0.0f;
            uint64 serial = 0;
            uint32 castSpell = 0;
            {
                std::istringstream f(step);
                std::string x;
                std::getline(f, x, ':'); katGameTime = std::stoll(x);
                std::getline(f, x, ':'); katMs = std::stoul(x);
                std::getline(f, x, ':'); serial = std::stoull(x);
                std::getline(f, x, ':'); castSpell = std::stoul(x);
            }
            owner.current = nullptr;
            if (serial)
            {
                Spell& c = casts[serial];
                c.m_spellInfo = hasProc && castSpell == proc.Id ? &proc : &otherSpell;
                c.m_absorbed = absorbed;
                owner.current = &c;
            }
            std::string res;
            if (hook == "apply")
            {
                std::vector<int32> before;
                for (Aura* a : owner.auraList)
                    before.push_back(a->mod.m_amount);
                s->OnBeforeApply(&aura, applyHook);
                s->OnAfterApply(&aura, applyHook);
                size_t n = 0;
                for (Aura* a : owner.auraList)
                    if (a->mod.m_amount != before[n++])
                        katOut += " amount:" + std::to_string(a->GetId()) + ":" + std::to_string(int(a->eff)) + ":" + std::to_string(a->mod.m_amount);
                if (smod && ownMod.mask != smask)
                {
                    char m[24];
                    snprintf(m, sizeof(m), "%llx", (unsigned long long)ownMod.mask);
                    katOut += std::string(" mask:") + m;
                }
                res = "applied";
                if (auto* f = dynamic_cast<spell_warrior_flurry*>(s))
                    res += " st=" + std::to_string(f->m_slamCastTimeMod ? -f->m_slamCastTimeMod->value : 0);
            }
            else if (hook == "value")
            {
                int32 v = s->OnAuraValueCalculate(&aura, katAuraCaster, &owner, &holder.proto, aura.eff, nullptr, valueIn);
                res = "value " + std::to_string(v);
            }
            else if (hook == "absorb")
            {
                int32 cur = absorbIn, rem = remainingIn;
                bool drop = true;
                s->OnAbsorb(&aura, cur, rem, drop, SPELL_DIRECT_DAMAGE);
                res = "absorb " + std::to_string(cur) + " " + std::to_string(rem) + " " + std::to_string(drop);
            }
            else if (hook == "init")
            {
                s->OnAuraInit(&aura);
                res = "init p=" + std::to_string(aura.isPeriodic) + ":" + std::to_string(aura.periodicTimer) + ":" +
                    std::to_string(int32(aura.mod.periodictime)) + " pos=" + std::to_string(aura.positive);
            }
            else if (hook == "pamount")
            {
                float amount = std::stof(keys_famount);
                s->OnPeriodicCalculateAmount(&aura, amount);
                uint32 b;
                memcpy(&b, &amount, 4);
                char t[32];
                snprintf(t, sizeof(t), "pamount %08x", b);
                res = t;
            }
            else if (hook == "pdamage")
            {
                float amount = std::stof(keys_famount);
                s->OnPeriodicDamageCalculateAmount(&aura, amount);
                uint32 b;
                memcpy(&b, &amount, 4);
                char t[32];
                snprintf(t, sizeof(t), "pdamage %08x", b);
                res = t;
            }
            else if (hook == "trigger")
            {
                SpellEntry const* trig = &otherSpell;
                s->OnPeriodicTrigger(&aura, &owner, &owner, nullptr, trig);
                res = trig ? "trig keep" : "trig cleared";
            }
            else if (hook == "afterdeal")
            {
                CleanDamage clean(0, BASE_ATTACK, MELEE_HIT_NORMAL, 0, 0);
                s->OnPeriodicDamageAfterDeal(&aura, 100, &clean);
                res = "dealt";
            }
            else if (hook == "periodic")
            {
                std::vector<int32> before;
                for (Aura* a : owner.auraList)
                    before.push_back(a->mod.m_amount);
                if (pkind == "tick")
                    s->OnPeriodicTick(&aura);
                else if (pkind == "dummy")
                    s->OnPeriodicDummy(&aura);
                else
                    s->OnPeriodicTickEnd(&aura);
                size_t n = 0;
                for (Aura* a : owner.auraList)
                    if (a->mod.m_amount != before[n++])
                        katOut += " amount:" + std::to_string(a->GetId()) + ":" + std::to_string(int(a->eff)) + ":" + std::to_string(a->mod.m_amount);
                res = "ticked";
            }
            else if (hook == "regen")
            {
                s->OnManaRegenCalculate(&aura, regenBase, regenMp5);
                uint32 bb, bm;
                memcpy(&bb, &regenBase, 4);
                memcpy(&bm, &regenMp5, 4);
                char b[64];
                snprintf(b, sizeof(b), "regen %08x %08x", bb, bm);
                res = b;
            }
            else if (hook == "check")
            {
                auto r = s->OnCheckProc(&owner, pVictim, &holder, procSpell, flag, ex, att, isVictim);
                res = !r ? "none" : *r == SPELL_PROC_TRIGGER_OK ? "c_ok" : *r == SPELL_PROC_TRIGGER_FAILED ? "c_failed" : "c_roll";
            }
            else
            {
                std::vector<int32> before;
                for (Aura* a : owner.auraList)
                    before.push_back(a->mod.m_amount);
                auto r = s->OnProc(&owner, pVictim, damage, int32(damage), &aura, procSpell, flag, ex, cooldown);
                size_t n = 0;
                for (Aura* a : owner.auraList)
                    if (a->mod.m_amount != before[n++])
                        katOut += " amount:" + std::to_string(a->GetId()) + ":" + std::to_string(int(a->eff)) + ":" + std::to_string(a->mod.m_amount);
                res = !r ? "none" : *r == SPELL_AURA_PROC_OK ? "ok" : *r == SPELL_AURA_PROC_FAILED ? "failed" : "cant";
            }
            if (auto* b = dynamic_cast<spell_priest_book_of_prayer*>(s))
                res += " st=" + std::to_string(b->m_previousHealingSpell);
            if (auto* e = dynamic_cast<spell_hunter_experimental_ammunition*>(s))
                res += " st=" + std::to_string(e->m_nextState);
            if (auto* r = dynamic_cast<spell_paladin_repent*>(s))
                res += " st=" + std::to_string(r->m_lastProcTime);
            if (auto* w = dynamic_cast<spell_item_whispers_of_aln*>(s); w && hook != "apply")
                res += " st=" + std::to_string(uint64(uint32(w->m_accumulatedDamage)) | uint64(w->m_released) << 32);
            if (katRadius != 0.0f)
            {
                std::ostringstream r;
                r << katRadius;
                res += " r=" + r.str();
            }
            if (!line.empty())
                line += " ;; ";
            line += res + " |" + (katOut.empty() ? " -" : katOut);
        }
        std::cout << line << "\n";
        delete s;
    }
}
