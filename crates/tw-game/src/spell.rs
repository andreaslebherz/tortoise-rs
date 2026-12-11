/*!
 * @brief Spell store: `spell_template` plus `spell_mod`/`spell_effect_mod` overrides, the cached and internal
 * flags C++ derives at load (`SpellMgr::LoadSpells`, `SpellModMgr::LoadSpellMods`,
 * `SpellMgr::AssignInternalSpellFlags`), and the predicates they use.
 */

use std::fmt::Write as _;

use tw_db::CRow;
use tw_db::mysql::Pool;
use tw_db::mysql::prelude::Queryable;

use crate::defines::attr::*;
use crate::defines::attr_ex::*;
use crate::defines::aura::*;
use crate::defines::class_flag::*;
use crate::defines::custom::*;
use crate::defines::dmg_class::*;
use crate::defines::effect::*;
use crate::defines::family::*;
use crate::defines::internal::*;
use crate::defines::mechanic::*;
use crate::defines::school::*;
use crate::defines::spellmod::*;
use crate::defines::target::*;

/** @brief Three effects per spell, as in 1.12. */
pub const MAX_EFFECT_INDEX: usize = 3;

/** @brief One spell as the C++ `SpellEntry` keeps it (the columns the server reads). */
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpellEntry {
    pub id: u32,
    pub school: u32,
    pub category: u32,
    pub dispel: u32,
    pub mechanic: u32,
    pub attributes: u32,
    pub attributes_ex: u32,
    pub attributes_ex2: u32,
    pub attributes_ex3: u32,
    pub attributes_ex4: u32,
    pub stances: u32,
    pub stances_not: u32,
    pub targets: u32,
    pub target_creature_type: u32,
    pub requires_spell_focus: u32,
    pub caster_aura_state: u32,
    pub target_aura_state: u32,
    pub casting_time_index: u32,
    pub recovery_time: u32,
    pub category_recovery_time: u32,
    pub interrupt_flags: u32,
    pub aura_interrupt_flags: u32,
    pub channel_interrupt_flags: u32,
    pub proc_flags: u32,
    pub proc_chance: u32,
    pub proc_charges: u32,
    pub max_level: u32,
    pub base_level: u32,
    pub spell_level: u32,
    pub duration_index: u32,
    pub power_type: u32,
    pub mana_cost: u32,
    pub mana_cost_per_level: u32,
    pub mana_per_second: u32,
    pub mana_per_second_per_level: u32,
    pub range_index: u32,
    pub speed: f32,
    pub stack_amount: u32,
    pub totem: [u32; 2],
    pub reagent: [i32; 8],
    pub reagent_count: [u32; 8],
    pub equipped_item_class: i32,
    pub equipped_item_sub_class_mask: i32,
    pub equipped_item_inventory_type_mask: i32,
    pub effect: [u32; 3],
    pub effect_die_sides: [i32; 3],
    pub effect_base_dice: [u32; 3],
    pub effect_dice_per_level: [f32; 3],
    pub effect_real_points_per_level: [f32; 3],
    pub effect_base_points: [i32; 3],
    pub effect_bonus_coefficient: [f32; 3],
    pub effect_mechanic: [u32; 3],
    pub effect_implicit_target_a: [u32; 3],
    pub effect_implicit_target_b: [u32; 3],
    pub effect_radius_index: [u32; 3],
    pub effect_apply_aura_name: [u32; 3],
    pub effect_amplitude: [u32; 3],
    pub effect_multiple_value: [f32; 3],
    pub effect_chain_target: [u32; 3],
    pub effect_item_type: [u32; 3],
    pub effect_misc_value: [i32; 3],
    pub effect_trigger_spell: [u32; 3],
    pub effect_points_per_combo_point: [f32; 3],
    pub spell_visual: u32,
    pub spell_icon_id: u32,
    pub active_icon_id: u32,
    pub spell_priority: u32,
    pub name: String,
    /** @brief `script_name`: the spell or aura script bound to the spell (`sScriptMgr`). */
    pub script_name: String,
    pub rank: String,
    pub mana_cost_percentage: u32,
    pub start_recovery_category: u32,
    pub start_recovery_time: u32,
    pub min_target_level: u32,
    pub max_target_level: u32,
    pub spell_family_name: u32,
    pub spell_family_flags: u64,
    pub max_affected_targets: u32,
    pub dmg_class: u32,
    pub prevention_type: u32,
    pub dmg_multiplier: [f32; 3],
    pub custom: u32,
    /** @brief `SPELL_INTERNAL_*` flags assigned at load. */
    pub internal: u32,
    pub is_binary: bool,
    pub is_dispel: bool,
    pub is_non_periodic_dispel: bool,
}

/** @brief `BitMask<uint64, flag>`: class flags are bit numbers in the 64-bit family mask. */
const fn cf(flag: u32) -> u64 {
    1u64 << flag
}

impl SpellEntry {
    /** @brief A fresh entry with the C++ member defaults (range 1, item class -1). */
    fn empty(id: u32) -> Self {
        Self { id, range_index: 1, equipped_item_class: -1, ..Default::default() }
    }

    /** @brief `SpellEntry::IsPassiveSpell`. */
    pub fn is_passive(&self) -> bool {
        self.attributes & SPELL_ATTR_PASSIVE != 0
    }

    /** @brief `SpellEntry::HasAura`. */
    pub fn has_aura(&self, aura: u32) -> bool {
        self.effect_apply_aura_name.contains(&aura)
    }

    /** @brief `SpellEntry::HasEffect`. */
    pub fn has_effect(&self, effect: u32) -> bool {
        self.effect.contains(&effect)
    }

    /** @brief `SpellEntry::CalculateSimpleValue`. */
    pub fn simple_value(&self, i: usize) -> i32 {
        self.effect_base_points[i].wrapping_add(self.effect_base_dice[i] as i32)
    }

    /** @brief `IsFitToFamily<family, flags...>`. */
    pub fn fits_family(&self, family: u32, mask: u64) -> bool {
        self.spell_family_name == family && self.spell_family_flags & mask != 0
    }

    /** @brief `InitCachedValues`: binary (resistible all-or-nothing), dispel, non-periodic dispel. */
    fn init_cached_values(&mut self) {
        self.is_binary = self.compute_binary();
        self.is_dispel = self.effect.contains(&SPELL_EFFECT_DISPEL);
        self.is_non_periodic_dispel = (0..MAX_EFFECT_INDEX).all(|i| {
            self.effect[i] == 0 || (self.effect[i] == SPELL_EFFECT_DISPEL && self.effect_radius_index[i] == 0)
        });
    }

    /** @brief `ComputeBinary`: magic, non-physical spells whose effects do no damage, only control. */
    fn compute_binary(&self) -> bool {
        if self.dmg_class != SPELL_DAMAGE_CLASS_MAGIC || self.school == SPELL_SCHOOL_NORMAL {
            return false;
        }
        let mut found = false;
        for eff in 0..MAX_EFFECT_INDEX {
            if found {
                break;
            }
            match self.effect[eff] {
                SPELL_EFFECT_INTERRUPT_CAST | SPELL_EFFECT_KNOCK_BACK => found = true,
                SPELL_EFFECT_APPLY_AURA => {
                    found = matches!(
                        self.effect_apply_aura_name[eff],
                        SPELL_AURA_MOD_DECREASE_SPEED
                            | SPELL_AURA_MOD_FEAR
                            | SPELL_AURA_MOD_STUN
                            | SPELL_AURA_MOD_PACIFY
                            | SPELL_AURA_MOD_ROOT
                            | SPELL_AURA_MOD_SILENCE
                            | SPELL_AURA_MOD_DISARM
                            | SPELL_AURA_MOD_RESISTANCE
                            | SPELL_AURA_MOD_DAMAGE_TAKEN
                    )
                }
                _ => {}
            }
        }
        // C'Thun's eye tentacle Mind Flay and giant tentacle Ground Rupture.
        found || self.id == 26143 || self.id == 26478
    }

    /** @brief `SpellEntry::IsPositiveSpell` without caster and victim. */
    pub fn is_positive_spell(&self, store: &SpellStore) -> bool {
        if self.attributes & SPELL_ATTR_NEGATIVE != 0 {
            return false;
        }
        (0..MAX_EFFECT_INDEX).all(|i| self.effect[i] == 0 || self.is_positive_effect(i, store))
    }

    /** @brief `SpellEntry::IsPositiveEffect` without caster and victim. */
    pub fn is_positive_effect(&self, i: usize, store: &SpellStore) -> bool {
        if self.custom & SPELL_CUSTOM_POSITIVE != 0 {
            return true;
        }
        if self.custom & SPELL_CUSTOM_NEGATIVE != 0 {
            return false;
        }
        // Hellfire damages the caster but is positive.
        if self.fits_family(SPELLFAMILY_WARLOCK, cf(CF_WARLOCK_HELLFIRE))
            && self.spell_icon_id == 937
            && self.spell_visual == 5423
        {
            return true;
        }
        let effect = self.effect[i];
        let mut aura_switch = false;
        match effect {
            SPELL_EFFECT_DUMMY => {
                if matches!(self.id, 10258 | 18153) {
                    return true;
                }
            }
            SPELL_EFFECT_HEAL | SPELL_EFFECT_LEARN_SPELL | SPELL_EFFECT_SKILL_STEP => return true,
            SPELL_EFFECT_INSTAKILL => {
                if self.effect_implicit_target_a[i] == TARGET_UNIT_CASTER
                    && self.effect_implicit_target_b[i] == TARGET_NONE
                {
                    return true;
                }
                return self.fits_family(SPELLFAMILY_WARLOCK, cf(CF_WARLOCK_VOIDWALKER_SPELLS));
            }
            // Without caster and victim the C++ switch falls through into the aura cases.
            SPELL_EFFECT_DISPEL | SPELL_EFFECT_APPLY_AURA | SPELL_EFFECT_APPLY_AURA_PET => aura_switch = true,
            _ => {}
        }
        if aura_switch {
            let value = self.simple_value(i);
            match self.effect_apply_aura_name[i] {
                SPELL_AURA_DUMMY => match self.id {
                    13139 | 23445 => return false,
                    27184 | 27190 | 27191 | 27201 | 27202 | 27203 => return true,
                    _ => {}
                },
                SPELL_AURA_MOD_DAMAGE_DONE
                | SPELL_AURA_MOD_RESISTANCE
                | SPELL_AURA_MOD_STAT
                | SPELL_AURA_MOD_SKILL
                | SPELL_AURA_MOD_DODGE_PERCENT
                | SPELL_AURA_MOD_HEALING_PCT
                | SPELL_AURA_MOD_HEALING_DONE
                | SPELL_AURA_MOD_SPELL_HEALING_OF_ARMOR_PERCENT => {
                    if value < 0 {
                        return false;
                    }
                }
                SPELL_AURA_MOD_DAMAGE_TAKEN => {
                    if value < 0 {
                        return true;
                    }
                }
                SPELL_AURA_MOD_SPELL_CRIT_CHANCE
                | SPELL_AURA_MOD_INCREASE_HEALTH_PERCENT
                | SPELL_AURA_MOD_DAMAGE_PERCENT_DONE => {
                    if value > 0 {
                        return true;
                    }
                }
                SPELL_AURA_MOD_INCREASE_HEALTH | SPELL_AURA_ADD_TARGET_TRIGGER => return true,
                SPELL_AURA_PERIODIC_TRIGGER_SPELL => {
                    let trigger = self.effect_trigger_spell[i];
                    if self.id != trigger
                        && let Some(t) = store.get(trigger)
                    {
                        for j in 0..MAX_EFFECT_INDEX {
                            if t.effect[j] != 0
                                && is_positive_target(t.effect_implicit_target_a[j], t.effect_implicit_target_b[j])
                                && !t.is_positive_effect(j, store)
                            {
                                return false;
                            }
                        }
                    }
                }
                SPELL_AURA_MOD_STUN => {
                    if i == 0 && self.effect[1] == 0 && self.effect[2] == 0 {
                        return false;
                    }
                }
                SPELL_AURA_MOD_PACIFY_SILENCE => return self.id == 24740,
                SPELL_AURA_MOD_SILENCE => return self.id == 24732,
                SPELL_AURA_MOD_ROOT
                | SPELL_AURA_GHOST
                | SPELL_AURA_PERIODIC_LEECH
                | SPELL_AURA_MOD_STALKED
                | SPELL_AURA_PERIODIC_DAMAGE_PERCENT
                | SPELL_AURA_MOD_DETECT_RANGE => return false,
                SPELL_AURA_PERIODIC_DAMAGE => {
                    if self.effect_implicit_target_a[i] == TARGET_UNIT_CASTER {
                        return false;
                    }
                }
                SPELL_AURA_MOD_DECREASE_SPEED => {
                    if self.effect_implicit_target_a[i] == TARGET_UNIT_CASTER
                        && self.spell_family_name == SPELLFAMILY_GENERIC
                    {
                        return false;
                    }
                    if self.attributes & SPELL_ATTR_NEGATIVE != 0 && i == 0 {
                        return false;
                    }
                }
                SPELL_AURA_MOD_SCALE => {
                    if self.id == 802 {
                        return true;
                    }
                }
                SPELL_AURA_MECHANIC_IMMUNITY => {
                    if matches!(
                        self.effect_misc_value[i] as u32,
                        MECHANIC_BANDAGE | MECHANIC_SHIELD | MECHANIC_MOUNT | MECHANIC_INVULNERABILITY
                    ) {
                        return false;
                    }
                }
                SPELL_AURA_ADD_FLAT_MODIFIER | SPELL_AURA_ADD_PCT_MODIFIER
                    if self.effect_misc_value[i] as u32 == SPELLMOD_COST && value > 0 => {
                        return false;
                    }
                _ => {}
            }
        }
        if !is_positive_target(self.effect_implicit_target_a[i], self.effect_implicit_target_b[i]) {
            return false;
        }
        self.attributes & SPELL_ATTR_NEGATIVE == 0
    }

    /** @brief The `SPELL_INTERNAL_*` flags of `AssignInternalSpellFlags` (custom flag kept). */
    fn internal_flags(&self, store: &SpellStore) -> u32 {
        let mut f = self.internal;
        let set = |f: &mut u32, cond: bool, flag: u32| {
            if cond {
                *f |= flag;
            }
        };
        set(&mut f, self.effect.iter().any(|&e| is_effect_applies_aura(e)), SPELL_INTERNAL_APPLIES_AURA);
        set(&mut f, self.applies_periodic_aura(), SPELL_INTERNAL_APPLIES_PERIODIC_AURA);
        set(&mut f, self.passive_stackable_with_ranks(), SPELL_INTERNAL_PASSIVE_STACK_WITH_RANKS);
        let positive = self.is_positive_spell(store);
        set(&mut f, positive, SPELL_INTERNAL_POSITIVE);
        set(&mut f, self.is_heal_spell(), SPELL_INTERNAL_HEAL);
        set(&mut f, self.effect.iter().any(|&e| is_direct_damage_effect(e)), SPELL_INTERNAL_DIRECT_DAMAGE);
        set(&mut f, self.caster_source_targets_only(), SPELL_INTERNAL_CASTER_SOURCE_TARGETS);
        let aoe = self.effect_implicit_target_a.iter().chain(&self.effect_implicit_target_b).any(|&t| is_area_effect_target(t));
        set(&mut f, aoe, SPELL_INTERNAL_AOE);
        set(&mut f, self.effect.iter().any(|&e| is_area_aura_effect(e)), SPELL_INTERNAL_AOE_AURA);
        let dismount = (0..MAX_EFFECT_INDEX).any(|i| {
            self.effect[i] == SPELL_EFFECT_APPLY_AURA
                && self.effect_apply_aura_name[i] == SPELL_AURA_MECHANIC_IMMUNITY
                && self.effect_misc_value[i] as u32 == MECHANIC_MOUNT
        });
        set(&mut f, dismount, SPELL_INTERNAL_DISMOUNT);
        set(&mut f, self.has_aura(SPELL_AURA_MOD_CHARM) || self.has_aura(SPELL_AURA_MOD_POSSESS), SPELL_INTERNAL_CHARM);
        let reflectable = self.dmg_class == SPELL_DAMAGE_CLASS_MAGIC
            && self.attributes & SPELL_ATTR_IS_ABILITY == 0
            && self.attributes_ex & SPELL_ATTR_EX_CANT_BE_REFLECTED == 0
            && self.attributes & SPELL_ATTR_UNAFFECTED_BY_INVULNERABILITY == 0
            && self.attributes & SPELL_ATTR_PASSIVE == 0
            && !positive;
        set(&mut f, reflectable, SPELL_INTERNAL_REFLECTABLE);
        f
    }

    /** @brief `SpellInternal::IsSpellAppliesPeriodicAura`: periodic auras and no direct effect. */
    fn applies_periodic_aura(&self) -> bool {
        let (mut periodic, mut direct) = (false, false);
        for i in 0..MAX_EFFECT_INDEX {
            match self.effect[i] {
                SPELL_EFFECT_SCHOOL_DAMAGE
                | SPELL_EFFECT_POWER_DRAIN
                | SPELL_EFFECT_HEALTH_LEECH
                | SPELL_EFFECT_ENVIRONMENTAL_DAMAGE
                | SPELL_EFFECT_POWER_BURN
                | SPELL_EFFECT_HEAL => direct = true,
                SPELL_EFFECT_APPLY_AURA => {
                    if matches!(
                        self.effect_apply_aura_name[i],
                        SPELL_AURA_PERIODIC_DAMAGE
                            | SPELL_AURA_PERIODIC_HEAL
                            | SPELL_AURA_PERIODIC_ENERGIZE
                            | SPELL_AURA_OBS_MOD_HEALTH
                            | SPELL_AURA_PERIODIC_LEECH
                            | SPELL_AURA_PERIODIC_HEALTH_FUNNEL
                            | SPELL_AURA_PERIODIC_MANA_LEECH
                            | SPELL_AURA_PERIODIC_DAMAGE_PERCENT
                            | SPELL_AURA_POWER_BURN_MANA
                            | SPELL_AURA_PERIODIC_TRIGGER_SPELL
                    ) {
                        periodic = true;
                    }
                }
                _ => {}
            }
        }
        periodic && !direct
    }

    /** @brief `SpellInternal::IsPassiveSpellStackableWithRanks`. */
    fn passive_stackable_with_ranks(&self) -> bool {
        self.is_passive()
            && !self.effect.iter().any(|&e| {
                matches!(e, SPELL_EFFECT_APPLY_AURA | SPELL_EFFECT_APPLY_AURA_PET | SPELL_EFFECT_APPLY_AREA_AURA_PARTY)
            })
    }

    /** @brief `SpellInternal::IsHealSpell`. */
    pub fn is_heal_spell(&self) -> bool {
        if self.spell_family_name == SPELLFAMILY_PALADIN
            && self.spell_family_flags & (cf(CF_PALADIN_FLASH_OF_LIGHT2) | cf(CF_PALADIN_HOLY_LIGHT2)) != 0
        {
            return true;
        }
        for i in 0..MAX_EFFECT_INDEX {
            match self.effect[i] {
                SPELL_EFFECT_HEAL | SPELL_EFFECT_HEAL_MAX_HEALTH => return true,
                SPELL_EFFECT_APPLY_AURA
                | SPELL_EFFECT_APPLY_AREA_AURA_FRIEND
                | SPELL_EFFECT_APPLY_AREA_AURA_PARTY
                | SPELL_EFFECT_APPLY_AREA_AURA_RAID
                | SPELL_EFFECT_APPLY_AREA_AURA_PET
                    if self.effect_apply_aura_name[i] == SPELL_AURA_PERIODIC_HEAL => {
                        return true;
                    }
                _ => {}
            }
        }
        false
    }

    /** @brief `SpellInternal::IsSpellWithCasterSourceTargetsOnly`. */
    fn caster_source_targets_only(&self) -> bool {
        for i in 0..MAX_EFFECT_INDEX {
            let (a, b) = (self.effect_implicit_target_a[i], self.effect_implicit_target_b[i]);
            if a != 0 && !is_caster_source_target(a) {
                return false;
            }
            if b != 0 && !is_caster_source_target(b) {
                return false;
            }
            if a == 0 && b == 0 {
                return false;
            }
        }
        true
    }

    /** @brief One line in the format of the C++ `OracleDump` spell dump (two lines with the internal flags). */
    pub fn dump(&self, out: &mut String) {
        let b = f32::to_bits;
        let _ = write!(
            out,
            "{} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {:x} {}",
            self.id,
            self.school,
            self.category,
            self.dispel,
            self.mechanic,
            self.attributes,
            self.attributes_ex,
            self.attributes_ex2,
            self.attributes_ex3,
            self.attributes_ex4,
            self.stances,
            self.stances_not,
            self.targets,
            self.target_creature_type,
            self.requires_spell_focus,
            self.caster_aura_state,
            self.target_aura_state,
            self.casting_time_index,
            self.recovery_time,
            self.category_recovery_time,
            self.interrupt_flags,
            self.aura_interrupt_flags,
            self.channel_interrupt_flags,
            self.proc_flags,
            self.proc_chance,
            self.proc_charges,
            self.max_level,
            self.base_level,
            self.spell_level,
            self.duration_index,
            self.power_type,
            self.mana_cost,
            self.mana_cost_per_level,
            self.mana_per_second,
            self.mana_per_second_per_level,
            b(self.speed),
            self.range_index
        );
        let _ = write!(out, " {} {} {}", self.stack_amount, self.totem[0], self.totem[1]);
        for i in 0..8 {
            let _ = write!(out, " {} {}", self.reagent[i], self.reagent_count[i]);
        }
        let _ = write!(
            out,
            " {} {} {}",
            self.equipped_item_class, self.equipped_item_sub_class_mask, self.equipped_item_inventory_type_mask
        );
        for i in 0..MAX_EFFECT_INDEX {
            let _ = write!(
                out,
                " | {} {} {} {:x} {:x} {} {:x} {} {} {} {} {} {} {:x} {} {} {} {} {:x} {:x}",
                self.effect[i],
                self.effect_die_sides[i],
                self.effect_base_dice[i],
                b(self.effect_dice_per_level[i]),
                b(self.effect_real_points_per_level[i]),
                self.effect_base_points[i],
                b(self.effect_bonus_coefficient[i]),
                self.effect_mechanic[i],
                self.effect_implicit_target_a[i],
                self.effect_implicit_target_b[i],
                self.effect_radius_index[i],
                self.effect_apply_aura_name[i],
                self.effect_amplitude[i],
                b(self.effect_multiple_value[i]),
                self.effect_chain_target[i],
                self.effect_item_type[i],
                self.effect_misc_value[i],
                self.effect_trigger_spell[i],
                b(self.effect_points_per_combo_point[i]),
                b(self.dmg_multiplier[i])
            );
        }
        let _ = writeln!(
            out,
            " | {} {} {} {} {} {} {} {} {} {:x} {} {} {} {} {:x} {}{}{}\t{}\t{}",
            self.spell_visual,
            self.spell_icon_id,
            self.active_icon_id,
            self.spell_priority,
            self.mana_cost_percentage,
            self.start_recovery_category,
            self.start_recovery_time,
            self.min_target_level,
            self.max_target_level,
            self.spell_family_flags,
            self.spell_family_name,
            self.max_affected_targets,
            self.dmg_class,
            self.prevention_type,
            self.custom,
            u8::from(self.is_binary),
            u8::from(self.is_dispel),
            u8::from(self.is_non_periodic_dispel),
            self.name,
            self.rank
        );
        let _ = writeln!(out, "I {} {:x}", self.id, self.internal);
    }
}

/** @brief `Spells::IsPositiveTarget`. */
pub fn is_positive_target(a: u32, b: u32) -> bool {
    match a {
        TARGET_UNIT_ENEMY
        | TARGET_ENUM_UNITS_ENEMY_AOE_AT_SRC_LOC
        | TARGET_ENUM_UNITS_ENEMY_AOE_AT_DEST_LOC
        | TARGET_ENUM_UNITS_ENEMY_IN_CONE_24
        | TARGET_ENUM_UNITS_ENEMY_AOE_AT_DYNOBJ_LOC
        | TARGET_LOCATION_CASTER_TARGET_POSITION => return false,
        TARGET_LOCATION_CASTER_SRC => {
            return matches!(
                b,
                TARGET_ENUM_UNITS_PARTY_AOE_AT_SRC_LOC
                    | TARGET_ENUM_UNITS_FRIEND_AOE_AT_SRC_LOC
                    | TARGET_ENUM_UNITS_SCRIPT_AOE_AT_SRC_LOC
            );
        }
        _ => {}
    }
    if b != 0 { is_positive_target(b, 0) } else { true }
}

/** @brief `Spells::IsCasterSourceTarget`. */
pub fn is_caster_source_target(t: u32) -> bool {
    matches!(
        t,
        TARGET_UNIT_CASTER
            | TARGET_UNIT_CASTER_PET
            | TARGET_ENUM_UNITS_PARTY_WITHIN_CASTER_RANGE
            | TARGET_ENUM_UNITS_ENEMY_IN_CONE_24
            | TARGET_UNIT_CASTER_MASTER
            | TARGET_LOCATION_UNIT_MINION_POSITION
            | TARGET_ENUM_UNITS_PARTY_AOE_AT_SRC_LOC
            | TARGET_ENUM_UNITS_PARTY_AOE_AT_DEST_LOC
            | TARGET_LOCATION_CASTER_FISHING_SPOT
            | TARGET_LOCATION_CASTER_FRONT_RIGHT
            | TARGET_LOCATION_CASTER_BACK_RIGHT
            | TARGET_LOCATION_CASTER_BACK_LEFT
            | TARGET_LOCATION_CASTER_FRONT_LEFT
            | TARGET_ENUM_GAMEOBJECTS_SCRIPT_AOE_AT_DEST_LOC
    )
}

/** @brief `Spells::IsAreaEffectTarget`. */
pub fn is_area_effect_target(t: u32) -> bool {
    matches!(
        t,
        TARGET_ENUM_UNITS_SCRIPT_AOE_AT_SRC_LOC
            | TARGET_ENUM_UNITS_SCRIPT_AOE_AT_DEST_LOC
            | TARGET_ENUM_UNITS_ENEMY_AOE_AT_SRC_LOC
            | TARGET_ENUM_UNITS_ENEMY_AOE_AT_DEST_LOC
            | TARGET_ENUM_UNITS_PARTY_WITHIN_CASTER_RANGE
            | TARGET_ENUM_UNITS_ENEMY_IN_CONE_24
            | TARGET_ENUM_UNITS_ENEMY_AOE_AT_DYNOBJ_LOC
            | TARGET_ENUM_UNITS_FRIEND_AOE_AT_SRC_LOC
            | TARGET_ENUM_UNITS_FRIEND_AOE_AT_DEST_LOC
            | TARGET_ENUM_UNITS_PARTY_AOE_AT_SRC_LOC
            | TARGET_ENUM_UNITS_PARTY_AOE_AT_DEST_LOC
            | TARGET_UNIT_FRIEND_AND_PARTY
            | TARGET_ENUM_GAMEOBJECTS_SCRIPT_AOE_AT_DEST_LOC
            | TARGET_ENUM_UNITS_RAID_WITHIN_CASTER_RANGE
            | TARGET_UNIT_RAID_AND_CLASS
    )
}

/** @brief `Spells::IsAreaAuraEffect`. */
pub fn is_area_aura_effect(e: u32) -> bool {
    matches!(
        e,
        SPELL_EFFECT_APPLY_AREA_AURA_PARTY
            | SPELL_EFFECT_APPLY_AREA_AURA_PET
            | SPELL_EFFECT_APPLY_AREA_AURA_RAID
            | SPELL_EFFECT_APPLY_AREA_AURA_ENEMY
            | SPELL_EFFECT_APPLY_AREA_AURA_FRIEND
            | SPELL_EFFECT_APPLY_AREA_AURA_OWNER
    )
}

/** @brief `Spells::IsEffectAppliesAura`. */
pub fn is_effect_applies_aura(e: u32) -> bool {
    e == SPELL_EFFECT_APPLY_AURA || e == SPELL_EFFECT_APPLY_AURA_PET || is_area_aura_effect(e)
}

/** @brief `Spells::IsDirectDamageEffect`. */
pub fn is_direct_damage_effect(e: u32) -> bool {
    matches!(
        e,
        SPELL_EFFECT_INSTAKILL
            | SPELL_EFFECT_SCHOOL_DAMAGE
            | SPELL_EFFECT_ENVIRONMENTAL_DAMAGE
            | SPELL_EFFECT_HEALTH_LEECH
            | SPELL_EFFECT_WEAPON_DAMAGE_NOSCHOOL
            | SPELL_EFFECT_WEAPON_PERCENT_DAMAGE
            | SPELL_EFFECT_WEAPON_DAMAGE
            | SPELL_EFFECT_POWER_BURN
            | SPELL_EFFECT_NORMALIZED_WEAPON_DMG
    )
}

/** @brief All spells, indexed by id (dense, as the C++ `mSpellEntryMap` vector). */
#[derive(Default)]
pub struct SpellStore {
    spells: Vec<Option<Box<SpellEntry>>>,
}

impl SpellStore {
    /** @brief The spell with this id, if it exists. */
    pub fn get(&self, id: u32) -> Option<&SpellEntry> {
        self.spells.get(id as usize).and_then(|s| s.as_deref())
    }

    /** @brief A store of the given spells (tests and tools). */
    pub fn from_spells(list: Vec<SpellEntry>) -> Self {
        let mut spells: Vec<Option<Box<SpellEntry>>> = Vec::new();
        for s in list {
            let id = s.id as usize;
            if spells.len() <= id {
                spells.resize_with(id + 1, || None);
            }
            spells[id] = Some(Box::new(s));
        }
        Self { spells }
    }

    /** @brief One past the highest id (`GetMaxSpellId`). */
    pub fn max_id(&self) -> u32 {
        self.spells.len() as u32
    }

    /** @brief Every spell in id order. */
    pub fn iter(&self) -> impl Iterator<Item = &SpellEntry> {
        self.spells.iter().filter_map(|s| s.as_deref())
    }

    /** @brief Loads spells as the C++ load sequence does: template, spell_mod, spell_effect_mod, hard-coded
     * fixes, internal flags. */
    pub fn load(world: &Pool) -> Result<Self, String> {
        let e = |e: tw_db::mysql::Error| e.to_string();
        let mut c = world.get_conn().map_err(e)?;
        let max: Option<u32> = c.query_first("SELECT MAX(entry) FROM spell_template").map_err(e)?;
        let mut store = SpellStore { spells: Vec::new() };
        store.spells.resize_with(max.map_or(0, |m| m as usize + 1), || None);
        for row in c.query_iter("SELECT * FROM spell_template").map_err(e)? {
            let r = CRow::new(row.map_err(e)?);
            let s = Self::from_template(&r);
            let id = s.id as usize;
            store.spells[id] = Some(Box::new(s));
        }
        store.apply_spell_mods(&mut c)?;
        store.apply_effect_mods(&mut c)?;
        store.apply_hardcoded_fixes();
        let flags: Vec<(usize, u32)> = store
            .spells
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.as_ref().map(|s| (i, s.internal_flags(&store))))
            .collect();
        for (i, f) in flags {
            if let Some(s) = store.spells[i].as_mut() {
                s.internal = f;
            }
        }
        Ok(store)
    }

    /** @brief One `spell_template` row (`SELECT *` column numbers as in `SpellMgr::LoadSpells`). */
    fn from_template(r: &CRow) -> SpellEntry {
        let mut s = SpellEntry::empty(r.u32(0));
        s.school = r.u32(1);
        s.category = r.u32(2);
        s.dispel = r.u32(4);
        s.mechanic = r.u32(5);
        s.attributes = r.u32(6);
        s.attributes_ex = r.u32(7);
        s.attributes_ex2 = r.u32(8);
        s.attributes_ex3 = r.u32(9);
        s.attributes_ex4 = r.u32(10);
        s.stances = r.u32(11);
        s.stances_not = r.u32(12);
        s.targets = r.u32(13);
        s.target_creature_type = r.u32(14);
        s.requires_spell_focus = r.u32(15);
        s.caster_aura_state = r.u32(16);
        s.target_aura_state = r.u32(17);
        s.casting_time_index = r.u32(18);
        s.recovery_time = r.u32(19);
        s.category_recovery_time = r.u32(20);
        s.interrupt_flags = r.u32(21);
        s.aura_interrupt_flags = r.u32(22);
        s.channel_interrupt_flags = r.u32(23);
        s.proc_flags = r.u32(24);
        s.proc_chance = r.u32(25);
        s.proc_charges = r.u32(26);
        s.max_level = r.u32(27);
        s.base_level = r.u32(28);
        s.spell_level = r.u32(29);
        s.duration_index = r.u32(30);
        s.power_type = r.u32(31);
        s.mana_cost = r.u32(32);
        s.mana_cost_per_level = r.u32(33);
        s.mana_per_second = r.u32(34);
        s.mana_per_second_per_level = r.u32(35);
        s.range_index = r.u32(36);
        s.speed = r.f32(37);
        s.stack_amount = r.u32(39);
        s.totem = [r.u32(40), r.u32(41)];
        for i in 0..8 {
            s.reagent[i] = r.i32(42 + i);
            s.reagent_count[i] = r.u32(50 + i);
        }
        s.equipped_item_class = r.i32(58);
        s.equipped_item_sub_class_mask = r.i32(59);
        s.equipped_item_inventory_type_mask = r.i32(60);
        for i in 0..MAX_EFFECT_INDEX {
            s.effect[i] = r.u32(61 + i);
            s.effect_die_sides[i] = r.i32(64 + i);
            s.effect_base_dice[i] = r.u32(67 + i);
            s.effect_dice_per_level[i] = r.f32(70 + i);
            s.effect_real_points_per_level[i] = r.f32(73 + i);
            s.effect_base_points[i] = r.i32(76 + i);
            s.effect_bonus_coefficient[i] = r.f32(79 + i);
            s.effect_mechanic[i] = r.u32(82 + i);
            s.effect_implicit_target_a[i] = r.u32(85 + i);
            s.effect_implicit_target_b[i] = r.u32(88 + i);
            s.effect_radius_index[i] = r.u32(91 + i);
            s.effect_apply_aura_name[i] = r.u32(94 + i);
            s.effect_amplitude[i] = r.u32(97 + i);
            s.effect_multiple_value[i] = r.f32(100 + i);
            s.effect_chain_target[i] = r.u32(103 + i);
            s.effect_item_type[i] = r.u32(106 + i);
            s.effect_misc_value[i] = r.i32(109 + i);
            s.effect_trigger_spell[i] = r.u32(112 + i);
            s.effect_points_per_combo_point[i] = r.f32(115 + i);
            s.dmg_multiplier[i] = r.f32(142 + i);
        }
        s.spell_visual = r.u32(118);
        s.spell_icon_id = r.u32(120);
        s.active_icon_id = r.u32(121);
        s.spell_priority = r.u32(122);
        s.name = r.string(123);
        s.script_name = r.string(149);
        s.rank = r.string(125);
        s.mana_cost_percentage = r.u32(131);
        s.start_recovery_category = r.u32(132);
        s.start_recovery_time = r.u32(133);
        s.min_target_level = r.u32(134);
        s.max_target_level = r.u32(135);
        s.spell_family_name = r.u32(136);
        s.spell_family_flags = r.u64(137);
        s.max_affected_targets = r.u32(138);
        s.dmg_class = r.u32(139);
        s.prevention_type = r.u32(140);
        s.custom = r.u32(148);
        s.init_cached_values();
        s
    }

    /** @brief `spell_mod`: negative keeps an unsigned column, -1 a signed one; with ENABLE_INSERT_NEW_SPELLS a row for a missing id below the
     * maximum creates an empty "CustomSpell". */
    fn apply_spell_mods(&mut self, c: &mut tw_db::mysql::PooledConn) -> Result<(), String> {
        let e = |e: tw_db::mysql::Error| e.to_string();
        let rows: Vec<CRow> = c
            .query_iter(
                "SELECT Id, procChance, procFlags, Custom, DurationIndex, \
                 Category, CastingTimeIndex, StackAmount, SpellIconID, activeIconID, manaCost, \
                 Attributes, AttributesEx, AttributesEx2, AttributesEx3, AttributesEx4, \
                 InterruptFlags, AuraInterruptFlags, ChannelInterruptFlags, Dispel, \
                 Stances, StancesNot, SpellVisual, ManaCostPercentage, StartRecoveryCategory, StartRecoveryTime, \
                 MaxTargetLevel, MaxAffectedTargets, DmgClass, \
                 rangeIndex, RecoveryTime, CategoryRecoveryTime, procCharges, SpellFamilyName, SpellFamilyFlags, \
                 Mechanic, EquippedItemClass FROM spell_mod",
            )
            .map_err(e)?
            .map(|r| r.map(CRow::new))
            .collect::<Result<_, _>>()
            .map_err(e)?;
        for r in rows {
            let id = r.u32(0);
            let idx = id as usize;
            if idx >= self.spells.len() {
                continue;
            }
            let s = self.spells[idx].get_or_insert_with(|| {
                let mut n = SpellEntry::empty(0);
                n.internal |= SPELL_INTERNAL_CUSTOM;
                n.name = "CustomSpell".into();
                Box::new(n)
            });
            s.id = id;
            // ModUInt32ValueIfExplicit: any negative value keeps the column.
            let m = |field: &mut u32, i: usize| {
                if r.i32(i) >= 0 {
                    *field = r.u32(i);
                }
            };
            m(&mut s.proc_chance, 1);
            m(&mut s.proc_flags, 2);
            m(&mut s.duration_index, 4);
            s.custom |= r.u32(3);
            m(&mut s.category, 5);
            m(&mut s.casting_time_index, 6);
            m(&mut s.stack_amount, 7);
            m(&mut s.spell_icon_id, 8);
            m(&mut s.active_icon_id, 9);
            m(&mut s.mana_cost, 10);
            m(&mut s.attributes, 11);
            m(&mut s.attributes_ex, 12);
            m(&mut s.attributes_ex2, 13);
            m(&mut s.attributes_ex3, 14);
            m(&mut s.attributes_ex4, 15);
            m(&mut s.interrupt_flags, 16);
            m(&mut s.aura_interrupt_flags, 17);
            m(&mut s.channel_interrupt_flags, 18);
            m(&mut s.dispel, 19);
            m(&mut s.stances, 20);
            m(&mut s.stances_not, 21);
            m(&mut s.spell_visual, 22);
            m(&mut s.mana_cost_percentage, 23);
            m(&mut s.start_recovery_category, 24);
            m(&mut s.start_recovery_time, 25);
            m(&mut s.max_target_level, 26);
            m(&mut s.max_affected_targets, 27);
            m(&mut s.dmg_class, 28);
            m(&mut s.range_index, 29);
            m(&mut s.recovery_time, 30);
            m(&mut s.category_recovery_time, 31);
            m(&mut s.proc_charges, 32);
            m(&mut s.spell_family_name, 33);
            let family = r.u64(34);
            if family != 0 {
                s.spell_family_flags = family;
            }
            m(&mut s.mechanic, 35);
            if r.i32(36) != -1 {
                s.equipped_item_class = r.i32(36);
            }
            s.init_cached_values();
        }
        Ok(())
    }

    /** @brief `spell_effect_mod`: per-effect overrides; cached values are not recomputed (as in C++). */
    fn apply_effect_mods(&mut self, c: &mut tw_db::mysql::PooledConn) -> Result<(), String> {
        let e = |e: tw_db::mysql::Error| e.to_string();
        let rows: Vec<CRow> = c
            .query_iter(
                "SELECT Id, EffectIndex, Effect, EffectApplyAuraName, EffectMechanic, EffectImplicitTargetA, \
                 EffectImplicitTargetB, EffectRadiusIndex, EffectItemType, EffectMiscValue, EffectTriggerSpell, \
                 EffectDieSides, EffectBaseDice, EffectBasePoints, EffectAmplitude, EffectChainTarget, \
                 EffectDicePerLevel, EffectRealPointsPerLevel, EffectPointsPerComboPoint, EffectMultipleValue \
                 FROM spell_effect_mod",
            )
            .map_err(e)?
            .map(|r| r.map(CRow::new))
            .collect::<Result<_, _>>()
            .map_err(e)?;
        for r in rows {
            let k = r.u32(1) as usize;
            let Some(Some(s)) = self.spells.get_mut(r.u32(0) as usize) else { continue };
            if k >= MAX_EFFECT_INDEX {
                continue;
            }
            let mu = |field: &mut u32, i: usize| {
                if r.i32(i) >= 0 {
                    *field = r.u32(i);
                }
            };
            let mi = |field: &mut i32, i: usize| {
                if r.i32(i) != -1 {
                    *field = r.i32(i);
                }
            };
            let mf = |field: &mut f32, i: usize| {
                if r.f32(i) != -1.0 {
                    *field = r.f32(i);
                }
            };
            mu(&mut s.effect[k], 2);
            mu(&mut s.effect_apply_aura_name[k], 3);
            mu(&mut s.effect_mechanic[k], 4);
            mu(&mut s.effect_implicit_target_a[k], 5);
            mu(&mut s.effect_implicit_target_b[k], 6);
            mu(&mut s.effect_radius_index[k], 7);
            mu(&mut s.effect_item_type[k], 8);
            mi(&mut s.effect_misc_value[k], 9);
            mu(&mut s.effect_trigger_spell[k], 10);
            mi(&mut s.effect_die_sides[k], 11);
            mu(&mut s.effect_base_dice[k], 12);
            mi(&mut s.effect_base_points[k], 13);
            mu(&mut s.effect_amplitude[k], 14);
            mu(&mut s.effect_chain_target[k], 15);
            mf(&mut s.effect_dice_per_level[k], 16);
            mf(&mut s.effect_real_points_per_level[k], 17);
            mf(&mut s.effect_points_per_combo_point[k], 18);
            mf(&mut s.effect_multiple_value[k], 19);
        }
        Ok(())
    }

    /** @brief The fixes `LoadSpellMods` hard-codes after the tables. */
    fn apply_hardcoded_fixes(&mut self) {
        let mut fix = |id: u32, f: &dyn Fn(&mut SpellEntry)| {
            if let Some(Some(s)) = self.spells.get_mut(id as usize) {
                f(s);
            }
        };
        // Flare: instant.
        fix(1543, &|s| s.speed = 0.0);
        // Seal of Command trigger: 0.5 s delay in melee range.
        fix(20424, &|s| s.speed = 10.0);
        // Divine Favor item mask for Holy Light (bigger than the column).
        fix(20216, &|s| s.effect_item_type[0] = 0x8020_2000);
    }

    /** @brief The whole store in the C++ `OracleDump` format. */
    pub fn dump(&self) -> String {
        let mut out = String::new();
        for s in self.iter() {
            s.dump(&mut out);
        }
        out
    }
}
