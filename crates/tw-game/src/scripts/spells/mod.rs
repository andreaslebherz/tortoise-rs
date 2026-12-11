/*!
 * @brief scripts/spells: the `AuraScript` proc hooks, one module per spell_<class>.cpp. Scripts are bound by
 * `spell_template.script_name` and dispatched here by that name. L1-checked against the C++ bodies by
 * tests/proc_script_parity.rs.
 */

mod druid;
mod hunter;
mod item;
mod mage;
mod paladin;
mod priest;
mod rogue;
mod shaman;
mod special;
mod turtle;
mod warlock;
mod warrior;

use tw_common::rng::MtRand;

use crate::proc_event::{ProcQuery, TriggerCheck};
use crate::proc_handler::{ProcAction, ProcAura, ProcContext, ProcHolder, ProcResult, ProcUnit};
use crate::spell::SpellEntry;
use crate::spell_maps::SpellMaps;

/** @brief Unit queries the scripts make; the world answers them (mangosd-rs `WorldView`). */
pub trait ProcWorld {
    /** @brief `HasAura(spell)` of the owner, the victim or another unit. */
    fn has_aura(&self, unit: ProcUnit, spell: u32) -> bool;
    /** @brief The victim's GUID (0 without one). */
    fn victim_guid(&self) -> u64;
    /** @brief `Spell::CalculatePowerCost(spell, owner)`. */
    fn power_cost(&self, spell: &SpellEntry) -> u32;
    /** @brief `owner->GetStat(STAT_AGILITY)`. */
    fn owner_agility(&self) -> f32;
    /** @brief `owner->HasInArc(victim)`. */
    fn owner_faces_victim(&self) -> bool;
    /** @brief `!owner->HasUnitState(UNIT_STAT_CAN_NOT_REACT)`. */
    fn owner_can_react(&self) -> bool;
    /** @brief `victim->GetHealthPercent()`. */
    fn victim_health_pct(&self) -> f32;
    /** @brief `owner->SelectRandomUnfriendlyTarget(victim, radius, false, true, true)`. */
    fn random_enemy_near_owner(&self, radius: f32, rng: &mut MtRand) -> Option<u64>;
    /** @brief `GetHealthPercent()` of another unit. */
    fn health_pct(&self, guid: u64) -> f32;
    /** @brief `owner->CalcArmorReducedDamage(unit, 100)`; None is the victim. */
    fn armor_reduced_100(&self, guid: Option<u64>) -> u32;
    /** @brief `owner->GetPowerType()`. */
    fn owner_power_type(&self) -> u32;
    /** @brief `owner->GetPower(power)`. */
    fn owner_power(&self, power: u32) -> u32;
    /** @brief `owner->GetMaxPower(power)`. */
    fn owner_max_power(&self, power: u32) -> u32;
    /** @brief `owner->GetStat(stat)`. */
    fn owner_stat(&self, stat: u32) -> f32;
    /** @brief `owner->IsMoving()` (MOVEFLAG_MASK_MOVING). */
    fn owner_moving(&self) -> bool;
    /** @brief `CalculateSimpleValue(eff)` of another spell (an aura's proto found by `GetAura`). */
    fn spell_simple_value(&self, spell: u32, eff: usize) -> i32;
    /** @brief `owner->GetCreateMana()`. */
    fn owner_create_mana(&self) -> u32;
    /** @brief `owner->GetCreateHealth()`. */
    fn owner_create_health(&self) -> u32;
    /** @brief `owner->GetCurrentSpell(CURRENT_GENERIC_SPELL)`. */
    fn current_spell(&self) -> Option<CurrentSpell>;
    /** @brief `unit->GetAura(spell, eff)`: its holder's stack and the effect's amount. */
    fn aura_stack(&self, unit: ProcUnit, spell: u32, eff: usize) -> Option<(u32, i32)>;
    /** @brief `sWorld.GetGameTime()` (unix seconds). */
    fn game_time(&self) -> i64;
    /** @brief `WorldTimer::getMSTime()`. */
    fn ms_time(&self) -> u32;
    /** @brief A script's per-owner memory (zeros until first written by `ProcAction::OwnerState`). */
    fn owner_state(&self, script: &'static str) -> [i64; 4];
    /** @brief `victim->ToCreature()->GetCreatureInfo()->mechanic_immune_mask`; None for no creature victim. */
    fn victim_creature_immune_mask(&self) -> Option<u32>;
    /** @brief The unit exists and `IsAlive()` (aura casters, which may be gone). */
    fn unit_alive(&self, unit: ProcUnit) -> bool;
    /** @brief `unit->HasSpellCooldown(spell)`. */
    fn unit_has_cooldown(&self, unit: ProcUnit, spell: u32) -> bool;
    /** @brief `owner->IsPlayer()`. */
    fn owner_is_player(&self) -> bool;
    /** @brief `victim->IsAlive()` (false without a victim). */
    fn victim_alive(&self) -> bool;
    /** @brief `GetSpellModOwner()->ApplySpellMod(spell, SPELLMOD_CHANCE_OF_SUCCESS, chance)`; unchanged without a
     * mod owner. */
    fn owner_chance_mod(&self, spell: &SpellEntry, chance: f32) -> f32;
    /** @brief The owner's GUID. */
    fn owner_guid(&self) -> u64;
    /** @brief Every aura effect on the unit, in holder order (`GetAurasByType` filters this). */
    fn unit_auras(&self, unit: ProcUnit) -> Vec<AuraView>;
    /** @brief `ToPlayer()->GetComboPoints()` (0 for creatures). */
    fn owner_combo_points(&self) -> u32;
    /** @brief `GetShapeshiftForm()`. */
    fn owner_form(&self) -> u32;
    /** @brief `ToPlayer()->GetSpellCritPercent(school)`. */
    fn owner_spell_crit(&self, school: u32) -> f32;
    /** @brief `FindLowestHpFriendlyUnit(radius)`. */
    fn lowest_hp_friend(&self, radius: f32) -> Option<u64>;
    /** @brief `spell->CalculateDuration(owner, victim)` in ms (-1 = permanent). */
    fn spell_duration(&self, spell: &SpellEntry) -> i32;
    /** @brief Whether the unit is in the world (`Aura::GetCaster()` is not null). */
    fn unit_exists(&self, unit: ProcUnit) -> bool;
    /** @brief `victim->IsPlayer()`. */
    fn victim_is_player(&self) -> bool;
    /** @brief The spells in the owner's cooldown map, ascending. */
    fn owner_cooldown_spells(&self) -> Vec<u32>;
    /** @brief The owner's main hand weapon: attack delay in ms and `isOneHandedWeapon()`. */
    fn owner_mainhand(&self) -> Option<(u32, bool)>;
    /** @brief `GetSpellModOwner()->ApplySpellMod(spell, op, value)`; unchanged without a mod owner. */
    fn owner_spell_mod(&self, spell: &SpellEntry, op: u32, value: f32) -> f32;
    /** @brief `SpellBaseDamageBonusDone(school_mask)` of the owner. */
    fn owner_spell_power(&self, school_mask: u32) -> i32;
    /** @brief The owner's first holder of `spell` (`GetSpellAuraHolder`). */
    fn owner_holder(&self, spell: u32) -> Option<HolderView>;
    /** @brief `GetSpellModOwner()->ApplySpellMod(spell id, op, value)` on an integer; unchanged without a mod owner. */
    fn owner_spell_mod_int(&self, spell: u32, op: u32, value: i32) -> i32;
    /** @brief `owner->IsValidAttackTarget(victim)`. */
    fn victim_attackable(&self) -> bool;
    /** @brief `spell->IsPositiveSpell()`. */
    fn is_positive(&self, spell: &SpellEntry) -> bool;
    /** @brief The temporary enchantment of the owner's main or off hand weapon (0 = none, or not a player). */
    fn owner_weapon_enchant(&self, offhand: bool) -> u32;
    /** @brief Whether the owner (a player) has a shield in the off hand. */
    fn owner_offhand_shield(&self) -> bool;
    /** @brief `owner->CalculateDamageAbsorbAndResist(caster, ...)` for direct spell damage: (absorb, resist). */
    fn owner_absorb_resist(&self, caster: ProcUnit, spell: &SpellEntry, damage: u32) -> (u32, i32);
    /** @brief `HasSpell(spell)`: the unit (a player) knows the spell. */
    fn unit_has_spell(&self, unit: ProcUnit, spell: u32) -> bool;
    /** @brief `GetPowerType()` of the victim; mana without one. */
    fn victim_power_type(&self) -> u32;
    /** @brief `GetClass()` of the victim, 0 without one. */
    fn victim_class(&self) -> u32;
    /** @brief `IsExtraAttacksLocked()` of the owner. */
    fn owner_extra_attacks_locked(&self) -> bool;
    /** @brief `GetHealth()` of the owner. */
    fn owner_health(&self) -> u32;
    /** @brief The owner's pet, else its charm, if that is a living demon (`IsControlledDemon`). */
    fn owner_demon(&self) -> Option<u64>;
    /** @brief `owner->IsWithinDistInMap(unit, dist)`. */
    fn unit_within(&self, unit: ProcUnit, dist: f32) -> bool;
    /** @brief The owner's base power cost of a spell: cost, per level and percent parts, without spell mods
     * (spell_shaman.cpp `CalculateBasePowerCost`). */
    fn owner_base_power_cost(&self, spell: &SpellEntry) -> u32;
}

/** @brief What scripts read of an aura holder. */
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HolderView {
    pub charges: u32,
    pub caster: u64,
    /** @brief `GetSpellProto()->procCharges`. */
    pub proc_charges: u32,
}

/** @brief One aura effect on a unit, with what scripts read of its spell. */
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AuraView {
    /** @brief Effect index of the aura in its holder. */
    pub eff: usize,
    pub spell: u32,
    pub family: u32,
    pub family_flags: u64,
    pub icon: u32,
    pub caster: u64,
    pub aura_type: u32,
    pub amount: i32,
    pub misc: i32,
    pub stack: u32,
}

/** @brief The owner's spell in cast. */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CurrentSpell {
    pub spell: u32,
    /** @brief Tells two casts of the same spell apart (C++ compares `Spell*`). */
    pub cast: u64,
    /** @brief `Spell::GetAbsorbedDamage()`. */
    pub absorbed: u32,
}

/** @brief A world with no other units (callers without one). */
pub struct NoWorld;

impl ProcWorld for NoWorld {
    fn has_aura(&self, _: ProcUnit, _: u32) -> bool {
        false
    }
    fn victim_guid(&self) -> u64 {
        0
    }
    fn power_cost(&self, _: &SpellEntry) -> u32 {
        0
    }
    fn owner_agility(&self) -> f32 {
        0.0
    }
    fn owner_faces_victim(&self) -> bool {
        true
    }
    fn owner_can_react(&self) -> bool {
        true
    }
    fn victim_health_pct(&self) -> f32 {
        100.0
    }
    fn random_enemy_near_owner(&self, _: f32, _: &mut MtRand) -> Option<u64> {
        None
    }
    fn health_pct(&self, _: u64) -> f32 {
        100.0
    }
    fn armor_reduced_100(&self, _: Option<u64>) -> u32 {
        100
    }
    fn owner_power_type(&self) -> u32 {
        0
    }
    fn owner_power(&self, _: u32) -> u32 {
        0
    }
    fn owner_stat(&self, _: u32) -> f32 {
        0.0
    }
    fn owner_moving(&self) -> bool {
        false
    }
    fn spell_simple_value(&self, _: u32, _: usize) -> i32 {
        0
    }
    fn owner_max_power(&self, _: u32) -> u32 {
        0
    }
    fn owner_create_mana(&self) -> u32 {
        0
    }
    fn owner_create_health(&self) -> u32 {
        0
    }
    fn current_spell(&self) -> Option<CurrentSpell> {
        None
    }
    fn aura_stack(&self, _: ProcUnit, _: u32, _: usize) -> Option<(u32, i32)> {
        None
    }
    fn game_time(&self) -> i64 {
        0
    }
    fn ms_time(&self) -> u32 {
        0
    }
    fn owner_state(&self, _: &'static str) -> [i64; 4] {
        [0; 4]
    }
    fn victim_creature_immune_mask(&self) -> Option<u32> {
        None
    }
    fn unit_alive(&self, _: ProcUnit) -> bool {
        false
    }
    fn unit_has_cooldown(&self, _: ProcUnit, _: u32) -> bool {
        false
    }
    fn owner_is_player(&self) -> bool {
        false
    }
    fn victim_alive(&self) -> bool {
        false
    }
    fn owner_chance_mod(&self, _: &SpellEntry, chance: f32) -> f32 {
        chance
    }
    fn owner_guid(&self) -> u64 {
        0
    }
    fn unit_auras(&self, _: ProcUnit) -> Vec<AuraView> {
        Vec::new()
    }
    fn owner_combo_points(&self) -> u32 {
        0
    }
    fn owner_form(&self) -> u32 {
        0
    }
    fn owner_spell_crit(&self, _: u32) -> f32 {
        0.0
    }
    fn lowest_hp_friend(&self, _: f32) -> Option<u64> {
        None
    }
    fn spell_duration(&self, _: &SpellEntry) -> i32 {
        0
    }
    fn unit_exists(&self, _: ProcUnit) -> bool {
        false
    }
    fn victim_is_player(&self) -> bool {
        false
    }
    fn owner_cooldown_spells(&self) -> Vec<u32> {
        Vec::new()
    }
    fn owner_mainhand(&self) -> Option<(u32, bool)> {
        None
    }
    fn owner_spell_mod(&self, _: &SpellEntry, _: u32, value: f32) -> f32 {
        value
    }
    fn owner_spell_power(&self, _: u32) -> i32 {
        0
    }
    fn unit_within(&self, _: ProcUnit, _: f32) -> bool {
        false
    }
    fn owner_holder(&self, _: u32) -> Option<HolderView> {
        None
    }
    fn owner_spell_mod_int(&self, _: u32, _: u32, value: i32) -> i32 {
        value
    }
    fn victim_attackable(&self) -> bool {
        false
    }
    fn is_positive(&self, _: &SpellEntry) -> bool {
        false
    }
    fn owner_weapon_enchant(&self, _: bool) -> u32 {
        0
    }
    fn owner_offhand_shield(&self) -> bool {
        false
    }
    fn owner_health(&self) -> u32 {
        0
    }
    fn victim_power_type(&self) -> u32 {
        0
    }
    fn unit_has_spell(&self, _: ProcUnit, _: u32) -> bool {
        false
    }
    fn owner_absorb_resist(&self, _: ProcUnit, _: &SpellEntry, _: u32) -> (u32, i32) {
        (0, 0)
    }
    fn victim_class(&self) -> u32 {
        0
    }
    fn owner_extra_attacks_locked(&self) -> bool {
        false
    }
    fn owner_demon(&self) -> Option<u64> {
        None
    }
    fn owner_base_power_cost(&self, _: &SpellEntry) -> u32 {
        0
    }
}

/** @brief `OnProc` of the holder's script; None when it has none or it defers to the aura type handler. */
/** @brief One `Aura::ApplyModifier` of a scripted aura, as `OnBeforeApply` / `OnAfterApply` see it. The aura's
 * target is the `ProcWorld` owner. */
pub struct AuraHook<'a> {
    pub spell: &'a SpellEntry,
    pub eff: usize,
    pub apply: bool,
    /** @brief `AuraRemoveMode` (removal only). */
    pub remove_mode: u32,
    pub caster: u64,
    pub stack: u32,
    /** @brief Remaining duration in ms. */
    pub duration: i32,
    pub aura_type: u32,
    pub amount: i32,
    pub misc: i32,
    /** @brief `periodictime`. */
    pub period: i32,
    /** @brief The holder's script state (as `on_proc` keeps it). */
    pub script_state: u64,
    /** @brief `GetAuraTicks()` (periodic hooks). */
    pub tick: u32,
    /** @brief `GetInitialAbsorbAmount()`. */
    pub initial_absorb: i32,
}

/** @brief Which periodic hook of `Aura::PeriodicTick` runs. */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeriodicHook {
    /** @brief `OnPeriodicTick`, before the tick's effect. */
    Tick,
    /** @brief `OnPeriodicDummy` (`PeriodicDummyTick` of a dummy aura). */
    Dummy,
    /** @brief `OnPeriodicTickEnd`, after it. */
    TickEnd,
}

/** @brief The periodic hooks of the scripts that have them. */
pub fn on_periodic(kind: PeriodicHook, hk: &AuraHook, world: &dyn ProcWorld, out: &mut Vec<ProcAction>) {
    match (kind, hk.spell.script_name.as_str()) {
        (PeriodicHook::Dummy, "spell_paladin_improved_devotion_aura") => paladin::improved_devotion_aura_dummy(hk, world, out),
        (PeriodicHook::Dummy, "spell_shaman_calming_river") => shaman::calming_river_dummy(hk, world, out),
        (PeriodicHook::Dummy, "spell_mage_arcane_meditation") => mage::arcane_meditation_dummy(hk, world, out),
        (PeriodicHook::TickEnd, "spell_mage_arcane_power") => mage::arcane_power_tick_end(hk, world, out),
        (PeriodicHook::Dummy, "spell_spell_momentum_passive") => special::spell_momentum_passive_dummy(hk, world, out),
        _ => {}
    }
}

/** @brief `OnPeriodicCalculateAmount`: a script rescales the amount of a periodic tick before it is dealt. */
pub fn on_periodic_calculate_amount(hk: &AuraHook, world: &dyn ProcWorld, amount: &mut f32) {
    if hk.spell.script_name == "spell_mage_arcane_power" {
        mage::arcane_power_calculate_amount(hk, world, amount);
    }
}

/**
 * @brief `OnPeriodicTrigger`: runs before a periodic trigger aura casts its spell; the owner is the trigger target.
 * Returns false when the script cleared the spell (no generic cast).
 */
pub fn on_periodic_trigger(hk: &AuraHook, world: &dyn ProcWorld, out: &mut Vec<ProcAction>) -> bool {
    match hk.spell.script_name.as_str() {
        "spell_druid_frenzied_regeneration" => druid::frenzied_regeneration_trigger(hk, world, out),
        "spell_shaman_mana_tide" => shaman::mana_tide_trigger(hk, out),
        "spell_item_earthshatterer_t3_aura" => item::earthshatterer_t3_trigger(world, out),
        _ => true,
    }
}

/** @brief `OnPeriodicDamageCalculateAmount`: a script rescales a periodic damage tick (after the generic amount
 * hook, before the damage bonus taken). The owner is the target, `hk.caster` the aura's caster. */
pub fn on_periodic_damage_calculate_amount(hk: &AuraHook, world: &dyn ProcWorld, maps: &SpellMaps, amount: &mut f32) {
    if hk.spell.script_name == "spell_warlock_drain_soul" {
        warlock::drain_soul_damage_amount(hk, world, maps, amount);
    }
}

/** @brief `OnPeriodicDamageAfterDeal`: after a periodic damage tick was dealt to the owner. */
pub fn on_periodic_damage_after_deal(hk: &AuraHook, world: &dyn ProcWorld, rng: &mut MtRand, out: &mut Vec<ProcAction>) {
    if hk.spell.script_name == "spell_warlock_curse_of_doom" {
        warlock::curse_of_doom_after_deal(hk, world, rng, out);
    }
}

/** @brief `AuraScript::OnAuraInit`: what a script sets on a new aura before it is applied (periodic timers of
 * dummy auras, the positive flag). */
pub fn on_aura_init(spell: &SpellEntry, a: &mut crate::aura::Aura) {
    let set_periodic = |a: &mut crate::aura::Aura, ms: i32| {
        a.is_periodic = true;
        a.tick_timer = ms;
        a.periodic = ms;
    };
    match spell.script_name.as_str() {
        "spell_hunter_alone_against_the_world" if a.eff == 1 && a.periodic != 0 => {
            let ms = a.periodic;
            set_periodic(a, ms);
        }
        "spell_mage_arcane_meditation" if a.eff == 1 && mage::is_arcane_meditation(spell.id) => set_periodic(a, 1000),
        "spell_paladin_improved_devotion_aura" => set_periodic(a, 1000),
        "spell_shaman_calming_river" => set_periodic(a, 5000),
        "spell_spell_momentum_passive" => set_periodic(a, 1000),
        "spell_mage_amplify_dampen_magic_aura" => match spell.id {
            8450 | 8455 => a.positive = false,
            8451 | 10169 => a.positive = true,
            _ => {}
        },
        _ => {}
    }
}

/** @brief `AuraScript::OnBeforeApply` and `OnAfterApply`. Both run here because their intents are applied
 * after the modifier change either way. */
pub fn on_after_apply(hk: &AuraHook, world: &dyn ProcWorld, out: &mut Vec<ProcAction>) {
    match hk.spell.script_name.as_str() {
        "spell_druid_efflorescence" => druid::efflorescence_after_apply(hk, world, out),
        "spell_druid_moonclaw" => druid::moonclaw_after_apply(hk, world, out),
        "spell_hunter_eyes_of_the_beast" => hunter::eyes_of_the_beast_after_apply(hk, world, out),
        "spell_item_endless_bond_target" => item::endless_bond_target_after_apply(hk, world, out),
        "spell_item_whispers_of_aln" => item::whispers_of_aln_after_apply(hk, world, out),
        "spell_discombobulate" => item::discombobulate_after_apply(hk, out),
        "spell_mage_icicles" => mage::icicles_after_apply(hk, out),
        "spell_mage_arcane_meditation" => mage::arcane_meditation_after_apply(hk, world, out),
        "spell_paladin_improved_devotion_aura" => paladin::improved_devotion_aura_after_apply(hk, out),
        "spell_priest_power_word_shield" => priest::power_word_shield_aura_after_apply(hk, world, out),
        "spell_shaman_elemental_weapons" => shaman::elemental_weapons_after_apply(hk, out),
        "spell_shadowmeld" => special::shadowmeld_after_apply(hk, world, out),
        "spell_dust_of_disappearance" => special::dust_of_disappearance_after_apply(hk, out),
        "spell_wisdom_of_the_makaru" => special::wisdom_of_the_makaru_after_apply(hk, out),
        "spell_frostfire" => special::frostfire_after_apply(hk, world, out),
        "spell_turtle_taming_quest_credit" => turtle::taming_quest_credit_before_apply(hk, world, out),
        _ => {}
    }
}

/** @brief What a spell-mod hook changes on its owner. The aura engine applies these inline, between the
 * modifier change and the next effect, as C++ runs `OnAfterApply` inside `Aura::ApplyModifier`. */
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ModEdit {
    /** @brief `aura->GetSpellModifier()->mask = mask`; no packet (C++ already sent the old mask). */
    SetMask(u64),
    /** @brief `AddExtraSpellModifier` + `AddSpellMod(mod, true)`: dropped with the aura's own mod. */
    AddExtra(crate::aura::SpellMod),
    /** @brief `AddSpellMod(mod, apply)` of a mod the script keeps in a member. */
    ScriptMod(crate::aura::SpellMod, bool),
    /** @brief `GetTarget()->ApplyCastTimePercentMod(amount, apply)`. */
    CastTimePercent(i32, bool),
    /** @brief New script state of the holder. */
    State(u64),
    /** @brief `GetModifier()->m_amount = amount` of the first holder of `spell`, effect `eff`. */
    SetAuraAmount { spell: u32, eff: usize, amount: i32 },
    /** @brief `UpdateSpeed(MOVE_RUN, ...)`: the world sends the new speed when it changed. */
    UpdateRunSpeed,
}

/** @brief Inputs of the spell-mod hooks (`OnAfterApply` of scripts that edit spell modifiers). */
#[derive(Clone, Copy, Debug)]
pub struct ModHook<'a> {
    pub spell: &'a SpellEntry,
    pub eff: usize,
    pub apply: bool,
    pub aura_type: u32,
    pub amount: i32,
    /** @brief `aura->GetSpellModifier()` is set (player owner, ADD_FLAT/PCT_MODIFIER effect). */
    pub has_spell_mod: bool,
    pub owner_is_player: bool,
    /** @brief `GetHolder()->GetAuraCharges()`. */
    pub charges: u32,
    /** @brief `sSpellMgr.GetSpellEntry(SLAM_R1)->GetCastTime(nullptr)`; None when the spell is missing. */
    pub slam_cast_time: Option<i32>,
    /** @brief Ghost Wolf (2645) on the owner: `CalculateSpellDamage` of its effect 1 now, when the first holder
     * has that effect. */
    pub ghost_wolf_speed: Option<i32>,
    pub script_state: u64,
}

/** @brief Scripts whose `OnAfterApply` only edits the owner's spell mods (run inline by the aura engine). */
pub fn is_mod_script(name: &str) -> bool {
    matches!(
        name,
        "spell_mage_arcane_rupture_buff" | "spell_mage_magic_attunement" | "spell_warrior_flurry" | "spell_shaman_ghost_wolf_speed"
    )
}

/** @brief `OnAfterApply` of the spell-mod scripts. */
pub fn on_after_apply_mods(h: &ModHook, out: &mut Vec<ModEdit>) {
    match h.spell.script_name.as_str() {
        "spell_mage_arcane_rupture_buff" => mage::arcane_rupture_buff_after_apply(h, out),
        "spell_mage_magic_attunement" => mage::magic_attunement_after_apply(h, out),
        "spell_warrior_flurry" => warrior::flurry_after_apply(h, out),
        "spell_shaman_ghost_wolf_speed" => shaman::ghost_wolf_speed_after_apply(h, out),
        _ => {}
    }
}

/** @brief `AuraScript::OnManaRegenCalculate` of one aura: edits the spirit (`base`) and mp5 parts of
 * `Player::UpdateManaRegen`. `water_shield_charges` is `GetWaterShieldCharges(owner)`. */
pub fn on_mana_regen_calculate(spell: &SpellEntry, eff: usize, amount: i32, water_shield_charges: u32, base: &mut f32, mp5: &mut f32) {
    if spell.script_name == "spell_shaman_improved_water_shield" {
        shaman::improved_water_shield_mana_regen(spell, eff, amount, water_shield_charges, base, mp5);
    }
}

/** @brief `GetWaterShieldCharges`: charges of the first Water Shield rank the owner has (`has(spell)` gives a
 * holder's charges). */
pub fn water_shield_charges(has: impl Fn(u32) -> Option<u32>) -> u32 {
    shaman::WATER_SHIELD_RANKS.iter().find_map(|&s| has(s)).unwrap_or(0)
}

/** @brief A triggered cast from an aura hook; `by_aura` passes the hook's aura as the triggering one. */
fn hook_cast(hk: &AuraHook, caster: ProcUnit, target: ProcUnit, spell: u32, by_aura: bool) -> ProcAction {
    ProcAction::Cast { caster, target, spell, by_spell: if by_aura { hk.spell.id } else { 0 }, cast_item: 0 }
}

/** @brief `unit->RemoveAurasDueToSpell(spell)`. */
fn hook_remove(unit: ProcUnit, spell: u32) -> ProcAction {
    ProcAction::RemoveAuras { unit, spell, caster: None, mode: crate::aura::remove_mode::AURA_REMOVE_BY_DEFAULT }
}

pub fn on_proc(
    ctx: &ProcContext,
    h: &ProcHolder,
    eff: usize,
    aura: &ProcAura,
    cooldown: u32,
    rng: &mut MtRand,
    out: &mut Vec<ProcAction>,
) -> Option<ProcResult> {
    Some(match h.spell.script_name.as_str() {
        "spell_rogue_blade_flurry" => rogue::blade_flurry(ctx, h, eff, rng, out),
        "spell_druid_aessinas_bloom" => return druid::aessinas_bloom(ctx, h),
        "spell_hunter_experimental_ammunition" => hunter::experimental_ammunition(ctx, h, aura, out),
        "spell_paladin_blessed_strikes" => paladin::blessed_strikes(ctx, h, rng, out),
        "spell_shaman_earth_shield" | "spell_shaman_water_shield" => return shaman::shell_on_shield(ctx, h, eff, out),
        "spell_item_corrupted_healing" => item::corrupted_healing(ctx, h, out),
        "spell_item_dreamwalker_healing_touch" => item::dreamwalker_healing_touch(ctx, h, out),
        "spell_item_dreamwalker_regrowth" => item::dreamwalker_regrowth(ctx, h, out),
        "spell_item_dreamwalker_rejuvenation" => item::dreamwalker_rejuvenation(ctx, h, out),
        "spell_item_greater_heal_t3" => item::self_cast(h, 28810, out),
        "spell_item_healing_touch_refund" => item::self_cast(h, 28848, out),
        "spell_item_lesser_healing_wave_relic" => item::self_cast(h, 28850, out),
        "spell_item_holy_power" => item::class_buff_proc(ctx, h, [28795, 28793, 28791, 28790], out),
        "spell_item_totemic_power" => item::class_buff_proc(ctx, h, [28824, 28825, 28826, 28827], out),
        "spell_item_impending_doom" => item::impending_doom(ctx, h, aura, out),
        "spell_item_whispers_of_aln" => item::whispers_of_aln(ctx, h, eff, aura, out),
        "spell_item_mana_surge" => item::mana_surge(ctx, h, out),
        "spell_item_oracle_healing_bonus" => item::oracle_healing_bonus(ctx, h, out),
        "spell_item_persistent_shield" => item::persistent_shield(ctx, h, out),
        "spell_item_ten_storms_lightning_shield" => item::ten_storms_lightning_shield(ctx, h, out),
        "spell_item_trifang_shredders" => item::trifang_shredders(ctx, h, rng, out),
        "spell_item_wild_regeneration" => return item::wild_regeneration(ctx),
        "spell_loop_of_infused_renewal" => item::loop_of_infused_renewal(ctx, out),
        "spell_vampirism" => special::vampirism(ctx, aura, out),
        "spell_warlock_cheat_death" => return warlock::cheat_death(ctx),
        "spell_warlock_felstone" => warlock::felstone(ctx, h, aura, out),
        "spell_warlock_pyroclasm" => warlock::pyroclasm(ctx, h, out),
        "spell_shaman_call_of_earth" => return shaman::call_of_earth(ctx, h, eff, aura, out),
        "spell_shaman_undertow" => return shaman::undertow(ctx, h, out),
        "spell_shaman_elemental_weapons" => return shaman::elemental_weapons(ctx, h, eff, aura, out),
        "spell_shaman_elemental_focus" => return shaman::elemental_focus(ctx, h, eff, out),
        "spell_shaman_lightning_shield" => shaman::lightning_shield(ctx, h, cooldown, out),
        "spell_shaman_tidal_surge" => return shaman::tidal_surge(ctx, h, eff, aura, out),
        "spell_paladin_daybreak_proc" => paladin::daybreak_proc(ctx, h, eff, out),
        "spell_paladin_illumination" => paladin::illumination(ctx, h, aura, out),
        "spell_paladin_judgement_of_light_wisdom" => paladin::judgement_of_light_wisdom(ctx, h, out),
        "spell_paladin_repent" => paladin::repent(ctx, h, eff, out),
        "spell_paladin_repentance_passive" => paladin::repentance_passive(ctx, out),
        "spell_paladin_righteous_defense" => paladin::righteous_defense(ctx, h, eff, out),
        "spell_paladin_sanctified_command" => paladin::sanctified_command(ctx, aura, out),
        "spell_paladin_seal_of_righteousness" => return paladin::seal_of_righteousness(ctx, h, eff, aura, rng, out),
        "spell_paladin_shield_specialization" => paladin::shield_specialization(ctx, h, eff, cooldown, out),
        "spell_hunter_improved_mend_pet" => hunter::improved_mend_pet(ctx, h, aura, rng, out),
        "spell_hunter_improved_primal_aspects" => hunter::improved_primal_aspects(ctx, h, eff, aura, out),
        "spell_hunter_lock_and_load" => hunter::lock_and_load(h, out),
        "spell_hunter_piercing_shots" => hunter::piercing_shots(ctx, h, aura, out),
        "spell_hunter_swift_aspects" => hunter::swift_aspects(ctx, h, out),
        "spell_druid_balance_of_all_things" => druid::balance_of_all_things(ctx, h, eff, aura, out),
        "spell_druid_carnage" => druid::carnage(ctx, h, eff, aura, rng, out),
        "spell_druid_cenarion_blessing" => druid::cenarion_blessing(ctx, h, out),
        "spell_druid_eclipse" => druid::eclipse(ctx, h, eff, aura, cooldown, out),
        "spell_druid_primal_fury" => return druid::primal_fury(ctx, eff),
        "spell_druid_thorns_explosion" => druid::thorns_explosion(ctx, h, eff, out),
        "spell_rogue_clean_escape" => rogue::clean_escape(ctx, h, out),
        "spell_rogue_honor_among_thieves" => rogue::honor_among_thieves(ctx, h, aura, cooldown, out),
        "spell_rogue_improved_ambush" => rogue::improved_ambush(h, eff, aura, out),
        "spell_rogue_setup" => rogue::setup(ctx, h, eff, out),
        "spell_rogue_shadow_of_death" => rogue::shadow_of_death(),
        "spell_warrior_flurry" => return warrior::flurry(eff, aura),
        "spell_warrior_blood_drinker" => warrior::blood_drinker(ctx, h, aura, out),
        "spell_warrior_sweeping_strikes" | "spell_adrift_strikes" => {
            warrior::sweeping_strikes(ctx, h, rng, out)
        }
        "spell_warrior_retaliation" => warrior::retaliation(ctx, h, out),
        "spell_priest_book_of_prayer" => priest::book_of_prayer(ctx, h, aura, out),
        "spell_priest_vampiric_embrace" => priest::vampiric_embrace(ctx, h, aura, out),
        "spell_priest_shadowguard" => priest::shadowguard(ctx, h, out),
        "spell_priest_blessed_recovery" => priest::blessed_recovery(ctx, h, aura, out),
        "spell_priest_elunes_grace" => priest::elunes_grace(ctx, h, eff, out),
        "spell_mage_magic_absorption" => mage::magic_absorption(ctx, h, eff, aura, out),
        "spell_mage_master_of_elements" => mage::master_of_elements(ctx, h, aura, out),
        "spell_mage_ignite" => mage::ignite(ctx, h, out),
        "spell_mage_combustion" => mage::combustion(ctx, h, out),
        "spell_mage_resonance_cascade" => mage::resonance_cascade(ctx, aura, out),
        "spell_mage_arcane_instability" => mage::arcane_instability(ctx, h, eff, aura, out),
        "spell_mage_improved_blizzard" => return mage::improved_blizzard(ctx, h, aura, out),
        "spell_mage_icicles_root" => mage::icicles_root(ctx, h, rng, out),
        _ => return None,
    })
}

/** @brief `OnCheckProc` of the aura's script, with the holder's new script state. */
pub fn on_check_proc(
    aura_spell: &SpellEntry,
    q: &ProcQuery,
    state: u64,
    maps: &SpellMaps,
    world: &dyn ProcWorld,
    rng: &mut MtRand,
) -> Option<(TriggerCheck, Option<u64>)> {
    match aura_spell.script_name.as_str() {
        "spell_rogue_setup" => Some((rogue::setup_check(aura_spell, q, world, rng), None)),
        "spell_druid_aessinas_bloom" => druid::aessinas_bloom_check(aura_spell, q, world).map(|c| (c, None)),
        "spell_hunter_coordinated_assault" => hunter::coordinated_assault_check(q, world).map(|c| (c, None)),
        "spell_item_bonus_healing" => item::bonus_healing_check(q, world).map(|c| (c, None)),
        "spell_item_unrelenting_strikes" => item::unrelenting_strikes_check(q, world).map(|c| (c, None)),
        "spell_item_vial_of_potent_venoms" => item::vial_of_potent_venoms_check(q).map(|c| (c, None)),
        "spell_loop_of_infused_renewal" => item::loop_of_infused_renewal_check(q).map(|c| (c, None)),
        "spell_freezing_cold_passive" => Some((special::freezing_cold_passive_check(q, rng), None)),
        "spell_warlock_consequences" => warlock::consequences_check(world).map(|c| (c, None)),
        "spell_warlock_pyroclasm" => Some((warlock::pyroclasm_check(aura_spell, q, world, rng), None)),
        "spell_warlock_shadow_vulnerability" => Some((warlock::shadow_vulnerability_check(aura_spell, q, world, rng), None)),
        "spell_warlock_unleashed_potential" => warlock::unleashed_potential_check(world).map(|c| (c, None)),
        "spell_shaman_call_of_earth" => shaman::call_of_earth_check(aura_spell, q, world).map(|c| (c, None)),
        "spell_shaman_elemental_weapons" => shaman::elemental_weapons_check(aura_spell, q, world).map(|c| (c, None)),
        "spell_shaman_lightning_speed" => Some((shaman::lightning_speed_check(q, rng), None)),
        "spell_shaman_stormstrike" => shaman::stormstrike_check(aura_spell, q).map(|c| (c, None)),
        "spell_shaman_tidal_surge" => shaman::tidal_surge_check(aura_spell, q, world).map(|c| (c, None)),
        "spell_paladin_conviction_seals" => paladin::conviction_seals_check(aura_spell, q, rng).map(|c| (c, None)),
        "spell_paladin_eye_for_an_eye" => Some((paladin::eye_for_an_eye_check(q), None)),
        "spell_paladin_improved_lay_on_hands" => Some((paladin::improved_lay_on_hands_check(q), None)),
        "spell_paladin_repentance_passive" => Some((paladin::repentance_passive_check(q, world), None)),
        "spell_paladin_sanctified_command" => Some((paladin::sanctified_command_check(q), None)),
        "spell_paladin_seal_of_righteousness" => paladin::seal_of_righteousness_check(q, rng).map(|c| (c, None)),
        "spell_hunter_experimental_ammunition" => Some((hunter::experimental_ammunition_check(q, world), None)),
        "spell_hunter_improved_primal_aspects" => hunter::improved_primal_aspects_check(q, world).map(|c| (c, None)),
        "spell_hunter_lock_and_load" | "spell_hunter_piercing_shots" => hunter::alive_victim_check(q, world).map(|c| (c, None)),
        "spell_hunter_swift_aspects" => hunter::swift_aspects_check(q, world).map(|c| (c, None)),
        "spell_mage_flash_freeze" => mage::flash_freeze_check(q, world).map(|c| (c, None)),
        "spell_priest_inspiration" => Some((priest::inspiration_check(q), None)),
        "spell_priest_book_of_prayer" => {
            let (c, s) = priest::book_of_prayer_check(q, state as u32, maps);
            Some((c, s.map(u64::from)))
        }
        _ => None,
    }
}

/** @brief `WorldTimer::getMSTimeDiff`: wraps around at 2^32. */
fn ms_diff(old: u32, new: u32) -> u32 {
    if old > new { (u32::MAX - old).wrapping_add(new).min(old - new) } else { new - old }
}

/** @brief The caster as `OnAuraValueCalculate` sees it, read by the world before the aura is built. */
#[derive(Clone, Debug, Default)]
pub struct ValueCaster {
    pub is_player: bool,
    /** @brief `GetTotalAttackPowerValue(BASE_ATTACK)`. */
    pub attack_power: f32,
    /** @brief `GetTotalAuraModifierByMiscMask(SPELL_AURA_MOD_MELEE_ATTACK_POWER_VERSUS, target creature type mask)`. */
    pub ap_versus_target: i32,
    pub combo_points: u32,
    /** @brief The caster's auras: (spell, effect, amount). */
    pub auras: Vec<(u32, usize, i32)>,
    pub max_health: u32,
    /** @brief `GetStat(STAT_SPIRIT)`. */
    pub spirit: f32,
    /** @brief UNIT_MOD_CAST_SPEED. */
    pub cast_speed_mod: f32,
    /** @brief Aura spells of `GetSpellModOwner()`; None when there is none (creatures). */
    pub mod_owner_auras: Option<Vec<u32>>,
    /** @brief `SpellBaseDamageBonusDone` for fire and shadow. */
    pub spell_power: [i32; 2],
}

/** @brief Everything the value hooks read besides the spell (`Aura` constructor and `SetStackAmount`). */
#[derive(Clone, Debug, Default)]
pub struct AuraValueCtx {
    /** @brief None: no caster (loaded auras). */
    pub caster: Option<ValueCaster>,
    /** @brief Aura spells of the target (the aura's owner). */
    pub target_auras: Vec<u32>,
    /** @brief UNIT_MOD_CAST_SPEED of the target. */
    pub target_cast_speed_mod: f32,
    /** @brief `SpellBaseDamageBonusDone` (fire, shadow) of the target's controlling player, else the caster player. */
    pub owner_spell_power: Option<[i32; 2]>,
    /** @brief `urand(100, 500)` drawn by the world for the Gnomish Death Ray tick aura. */
    pub death_ray_roll: u32,
}

/** @brief The script has an `OnAbsorb` hook. */
pub fn has_absorb_hook(name: &str) -> bool {
    name == "spell_shaman_earthen_bulwark"
}

/** @brief `AuraScript::OnAbsorb`: may lower the shield's share `current` of `remaining` damage and keep its
 * charge (`drop_charge` false). */
pub fn on_absorb(s: &SpellEntry, eff: usize, current: &mut i32, remaining: &mut i32, drop_charge: &mut bool) {
    if s.script_name == "spell_shaman_earthen_bulwark" {
        shaman::earthen_bulwark_absorb(s, eff, current, remaining, drop_charge);
    }
}

/** @brief The script has an `OnAuraValueCalculate` hook. */
pub fn has_value_hook(name: &str) -> bool {
    matches!(
        name,
        "spell_item_gnomish_death_ray_periodic"
            | "spell_rogue_exploit_vulnerability"
            | "spell_rogue_rupture"
            | "spell_rogue_cloaked_in_shadows"
            | "spell_warlock_rapid_deterioration"
            | "spell_warlock_unleashed_potential_effect"
            | "spell_druid_tree_of_life_aura"
            | "spell_paladin_vengeance"
            | "spell_shaman_stoneskin"
    )
}

/**
 * @brief `AuraScript::OnAuraValueCalculate`: the amount of effect `eff` of a new aura (or a restacked one), after the
 * caster's value times the stack. `added_by_spell` is `SpellAuraHolder::IsAddedBySpell`.
 */
pub fn on_aura_value_calculate(
    s: &SpellEntry, eff: usize, stack: u32, added_by_spell: bool, ctx: &AuraValueCtx, spells: &crate::spell::SpellStore, value: i32,
) -> i32 {
    match s.script_name.as_str() {
        "spell_item_gnomish_death_ray_periodic" => ctx.death_ray_roll as i32,
        "spell_rogue_exploit_vulnerability" => rogue::exploit_vulnerability_value(ctx, eff, value),
        "spell_rogue_rupture" => rogue::rupture_value(s, ctx, eff, value),
        "spell_rogue_cloaked_in_shadows" => rogue::cloaked_in_shadows_value(ctx, eff, value),
        "spell_warlock_rapid_deterioration" => warlock::rapid_deterioration_value(s, ctx, eff, value),
        "spell_warlock_unleashed_potential_effect" => warlock::unleashed_potential_effect_value(s, ctx, eff, stack, value),
        "spell_druid_tree_of_life_aura" => druid::tree_of_life_value(ctx, added_by_spell, value),
        "spell_paladin_vengeance" => paladin::vengeance_value(s, ctx, eff, value),
        "spell_shaman_stoneskin" => shaman::stoneskin_value(ctx, spells, eff, value),
        _ => value,
    }
}

/** @brief C++ `int32(float)` on x86 (cvttss2si): out of range or NaN gives `INT32_MIN`, where Rust `as` saturates. */
fn float_to_int32(v: f32) -> i32 {
    if v.is_nan() || v >= 2_147_483_648.0 || v < -2_147_483_648.0 { i32::MIN } else { v as i32 }
}

/** @brief `CastCustomSpell` with base point 0 set. */
fn custom(caster: ProcUnit, target: ProcUnit, spell: u32, bp0: i32, h: &ProcHolder) -> ProcAction {
    let bp = [Some(bp0), None, None];
    ProcAction::CastCustom {
        caster,
        target,
        spell,
        bp,
        by_spell: h.spell.id,
        cast_item: 0,
    }
}

/** @brief Triggered `CastSpell` by the owner. */
fn cast(target: ProcUnit, spell: u32, h: &ProcHolder) -> ProcAction {
    ProcAction::Cast {
        caster: ProcUnit::Owner,
        target,
        spell,
        by_spell: h.spell.id,
        cast_item: 0,
    }
}
