/*!
 * @brief The player stat system: the C++ `Unit` modifier groups (`m_auraModifiersGroup`, `m_auraBaseMod`,
 * attack power mods, weapon damage, attack speed), the aura handlers that change them, item bonuses
 * (`_ApplyItemBonuses`, weapon-dependent aura mods), `InitStatsForLevel` and `StatSystem.cpp`'s
 * `UpdateAllStats`. Values land in the update fields exactly as C++ writes them (float math in the same
 * order, no fused multiply-add).
 */

use crate::aura::AuraEvent;
use crate::defines::aura::*;
use crate::defines::unit_mods::*;
use crate::spell::SpellStore;

/** @brief Update field access for the stat code (`tw-kernel` fields implement it). */
pub trait FieldStore {
    fn get(&self, index: u16) -> u32;
    fn set(&mut self, index: u16, value: u32);
    fn get_f32(&self, index: u16) -> f32 {
        f32::from_bits(self.get(index))
    }
    fn set_f32(&mut self, index: u16, value: f32) {
        self.set(index, value.to_bits());
    }
}

/** @brief Update field indices used here (1.12 layout). */
pub mod f {
    pub const UNIT_FIELD_HEALTH: u16 = 0x0016;
    pub const UNIT_FIELD_POWER1: u16 = 0x0017;
    pub const UNIT_FIELD_MAXHEALTH: u16 = 0x001c;
    pub const UNIT_FIELD_MAXPOWER1: u16 = 0x001d;
    pub const UNIT_FIELD_BYTES_0: u16 = 0x0024;
    pub const UNIT_FIELD_FLAGS: u16 = 0x002e;
    pub const UNIT_FIELD_AURASTATE: u16 = 0x007d;
    pub const UNIT_FIELD_BASEATTACKTIME: u16 = 0x007e;
    pub const UNIT_FIELD_RANGEDATTACKTIME: u16 = 0x0080;
    pub const UNIT_FIELD_MINDAMAGE: u16 = 0x0086;
    pub const UNIT_FIELD_MAXDAMAGE: u16 = 0x0087;
    pub const UNIT_FIELD_MINOFFHANDDAMAGE: u16 = 0x0088;
    pub const UNIT_FIELD_MAXOFFHANDDAMAGE: u16 = 0x0089;
    pub const UNIT_MOD_CAST_SPEED: u16 = 0x0091;
    pub const UNIT_FIELD_STAT0: u16 = 0x0096;
    pub const UNIT_FIELD_RESISTANCES: u16 = 0x009b;
    pub const UNIT_FIELD_BASE_MANA: u16 = 0x00a2;
    pub const UNIT_FIELD_BASE_HEALTH: u16 = 0x00a3;
    pub const UNIT_FIELD_ATTACK_POWER: u16 = 0x00a5;
    pub const UNIT_FIELD_ATTACK_POWER_MODS: u16 = 0x00a6;
    pub const UNIT_FIELD_ATTACK_POWER_MULTIPLIER: u16 = 0x00a7;
    pub const UNIT_FIELD_RANGED_ATTACK_POWER: u16 = 0x00a8;
    pub const UNIT_FIELD_RANGED_ATTACK_POWER_MODS: u16 = 0x00a9;
    pub const UNIT_FIELD_RANGED_ATTACK_POWER_MULTIPLIER: u16 = 0x00aa;
    pub const UNIT_FIELD_MINRANGEDDAMAGE: u16 = 0x00ab;
    pub const UNIT_FIELD_MAXRANGEDDAMAGE: u16 = 0x00ac;
    pub const UNIT_FIELD_POWER_COST_MODIFIER: u16 = 0x00ad;
    pub const UNIT_FIELD_POWER_COST_MULTIPLIER: u16 = 0x00b4;
    pub const PLAYER_FLAGS: u16 = 0x00be;
    pub const PLAYER_BLOCK_PERCENTAGE: u16 = 0x0452;
    pub const PLAYER_DODGE_PERCENTAGE: u16 = 0x0453;
    pub const PLAYER_PARRY_PERCENTAGE: u16 = 0x0454;
    pub const PLAYER_CRIT_PERCENTAGE: u16 = 0x0455;
    pub const PLAYER_RANGED_CRIT_PERCENTAGE: u16 = 0x0456;
    pub const PLAYER_FIELD_POSSTAT0: u16 = 0x0499;
    pub const PLAYER_FIELD_NEGSTAT0: u16 = 0x049e;
    pub const PLAYER_FIELD_RES_BUFF_MODS_POSITIVE: u16 = 0x04a3;
    pub const PLAYER_FIELD_RES_BUFF_MODS_NEGATIVE: u16 = 0x04aa;
    pub const PLAYER_FIELD_MOD_DAMAGE_DONE_POS: u16 = 0x04b1;
    pub const PLAYER_FIELD_MOD_DAMAGE_DONE_NEG: u16 = 0x04b8;
    pub const PLAYER_FIELD_MOD_DAMAGE_DONE_PCT: u16 = 0x04bf;
    pub const PLAYER_FIELD_BYTES2: u16 = 0x04ec;
}

const BASE_VALUE: usize = 0;
const BASE_PCT: usize = 1;
const TOTAL_VALUE: usize = 2;
const TOTAL_PCT: usize = 3;

const CRIT_PERCENTAGE: usize = 0;
const RANGED_CRIT_PERCENTAGE: usize = 1;
const SHIELD_BLOCK_VALUE: usize = 2;
const FLAT_MOD: usize = 0;
const PCT_MOD: usize = 1;

pub const BASE_ATTACK: usize = 0;
pub const OFF_ATTACK: usize = 1;
pub const RANGED_ATTACK: usize = 2;

const BASE_MINDAMAGE: f32 = 1.0;
const BASE_MAXDAMAGE: f32 = 2.0;

const CLASS_WARRIOR: u8 = 1;
const CLASS_PALADIN: u8 = 2;
const CLASS_HUNTER: u8 = 3;
const CLASS_ROGUE: u8 = 4;
const CLASS_PRIEST: u8 = 5;
const CLASS_SHAMAN: u8 = 7;
const CLASS_MAGE: u8 = 8;
const CLASS_WARLOCK: u8 = 9;
const CLASS_DRUID: u8 = 11;
/** @brief `CLASSMASK_WAND_USERS`: priest, mage, warlock. */
const CLASSMASK_WAND_USERS: u32 = (1 << (5 - 1)) | (1 << (8 - 1)) | (1 << (9 - 1));

const SKILL_DEFENSE: u32 = 95;
const SKILL_UNARMED: u32 = 162;

const UNIT_FLAG_DISARMED: u32 = 0x0020_0000;
const SPELL_SCHOOL_MASK_NORMAL: i32 = 1;
const SPELL_SCHOOL_MASK_MAGIC: i32 = 0x7E;
const TARGET_FLAG_ITEM: u32 = 0x10;

/** @brief An equipped item as the stat code sees it. */
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EquippedItem {
    pub guid: u64,
    pub entry: u32,
    pub class: u32,
    pub subclass: u32,
    pub inventory_type: u32,
    pub delay: u32,
    pub broken: bool,
    pub ammo_type: u32,
    /** @brief `ItemPrototype::Armor`. */
    pub armor: u32,
}

impl EquippedItem {
    /** @brief `ItemPrototype::GetProficiencySkill` for weapons. */
    fn weapon_skill(&self) -> u32 {
        const SKILLS: [u32; 21] =
            [44, 172, 45, 46, 54, 160, 229, 43, 55, 0, 136, 0, 0, 162, 0, 173, 176, 253, 226, 228, 356];
        if self.class != 2 {
            return 0;
        }
        SKILLS.get(self.subclass as usize).copied().unwrap_or(0)
    }

    /** @brief `Item::IsFitToSpellRequirements`. */
    fn fits(&self, s: &crate::spell::SpellEntry) -> bool {
        if s.equipped_item_class != -1 {
            if s.id == 13419 && self.inventory_type == 16 {
                return true;
            }
            if s.equipped_item_class != self.class as i32 {
                return false;
            }
            if s.equipped_item_sub_class_mask != 0 && s.equipped_item_sub_class_mask & (1 << self.subclass) == 0 {
                return false;
            }
        }
        !(s.equipped_item_inventory_type_mask != 0
            && s.targets & TARGET_FLAG_ITEM != 0
            && s.equipped_item_inventory_type_mask & (1 << self.inventory_type) == 0)
    }
}

/** @brief One aura the stat code tracks (`m_modAuras` entry with its applied state). */
#[derive(Clone, Debug)]
struct TrackedAura {
    serial: u64,
    eff: usize,
    spell: u32,
    aura_type: u32,
    amount: i32,
    misc: i32,
    cast_item: u64,
    applied: bool,
}

/** @brief `AttackPowerModInfo`. */
#[derive(Clone, Copy, Debug)]
struct ApMods {
    positive: f32,
    negative: f32,
    multiplier: f32,
}

/** @brief Stat state of one player. */
#[derive(Clone, Debug)]
pub struct PlayerStats {
    pub class: u8,
    pub level: u32,
    pub form: u32,
    mods: [[f32; 4]; UNIT_MOD_END as usize],
    create_stats: [f32; 5],
    create_resist: [i32; 7],
    base_mods: [[f32; 2]; 3],
    ap: [ApMods; 2],
    weapon_damage: [[[f32; 2]; 5]; 3],
    attack_speed_pct: [f32; 3],
    recalc_damage_pct: [f32; 3],
    ammo_dps: f32,
    pub can_parry: bool,
    pub can_block: bool,
    pub can_dual_wield: bool,
    /** @brief Equipped weapons per attack type and the off-hand/shield slot item. */
    pub weapons: [Option<EquippedItem>; 3],
    pub offhand_item: Option<EquippedItem>,
    /** @brief Skill (value, max, bonus word from the spell book) per skill id, synced from the book. */
    pub skills: std::collections::HashMap<u32, (u16, u16, u32)>,
    /** @brief Skill bonuses from MOD_SKILL auras: skill -> (temporary, permanent). */
    pub skill_aura_bonus: std::collections::HashMap<u32, (i16, i16)>,
    auras: Vec<TrackedAura>,
}

impl PlayerStats {
    /** @brief The constructor defaults of `Unit` and `Player`. */
    pub fn new(class: u8, level: u32) -> Self {
        let mut mods = [[0.0, 1.0, 0.0, 1.0]; UNIT_MOD_END as usize];
        // implement 50% base damage from offhand
        mods[UNIT_MOD_DAMAGE_OFFHAND as usize][TOTAL_PCT] = 0.5;
        let mut weapon_damage = [[[0.0; 2]; 5]; 3];
        for w in &mut weapon_damage {
            w[0] = [BASE_MINDAMAGE, BASE_MAXDAMAGE];
        }
        Self {
            class,
            level,
            form: 0,
            mods,
            create_stats: [0.0; 5],
            create_resist: [0; 7],
            base_mods: [[0.0, 1.0]; 3],
            ap: [ApMods { positive: 0.0, negative: 0.0, multiplier: 1.0 }; 2],
            weapon_damage,
            attack_speed_pct: [1.0; 3],
            recalc_damage_pct: [1.0; 3],
            ammo_dps: 0.0,
            can_parry: false,
            can_block: false,
            can_dual_wield: false,
            weapons: [None; 3],
            offhand_item: None,
            skills: std::collections::HashMap::new(),
            skill_aura_bonus: std::collections::HashMap::new(),
            auras: Vec::new(),
        }
    }

    fn class_mask(&self) -> u32 {
        1 << (self.class - 1)
    }

    fn feral(&self) -> bool {
        matches!(self.form, 1 | 5 | 8)
    }

    /** @brief `Unit::CanUseEquippedWeapon`. */
    pub fn can_use_weapon(&self, fs: &dyn FieldStore, att: usize) -> bool {
        if self.feral() {
            return false;
        }
        att != BASE_ATTACK || fs.get(f::UNIT_FIELD_FLAGS) & UNIT_FLAG_DISARMED == 0
    }

    /** @brief `GetWeaponForAttack(att, nonbroken, useable)`. */
    pub fn weapon(&self, fs: &dyn FieldStore, att: usize, nonbroken: bool, useable: bool) -> Option<EquippedItem> {
        let w = self.weapons[att]?;
        if w.class != 2 || (useable && !self.can_use_weapon(fs, att)) || (nonbroken && w.broken) {
            return None;
        }
        Some(w)
    }

    /** @brief The skill bonus word: spell book bonus plus aura bonuses (temporary low, permanent high). */
    pub fn skill_bonus_word(&self, skill: u32) -> u32 {
        let book = self.skills.get(&skill).map_or(0, |e| e.2);
        let (t, p) = self.skill_aura_bonus.get(&skill).copied().unwrap_or((0, 0));
        let temp = (book as u16 as i16).wrapping_add(t);
        let perm = ((book >> 16) as u16 as i16).wrapping_add(p);
        u32::from(temp as u16) | (u32::from(perm as u16) << 16)
    }

    /** @brief `GetSkillValue`: value with permanent and temporary bonus, at least 0. */
    pub fn skill_value(&self, skill: u32) -> u32 {
        self.skills.get(&skill).map_or(0, |&(v, _, _)| {
            let bonus = self.skill_bonus_word(skill);
            let total = i32::from(v) + i32::from(bonus as u16 as i16) + i32::from((bonus >> 16) as u16 as i16);
            total.max(0) as u32
        })
    }

    fn skill_max_for_level(&self) -> u32 {
        self.level * 5
    }

    /** @brief `HandleStatModifier` without the immediate recalculation (`CanModifyStats` is false while
     * loading; `update_all_stats` recomputes everything at the end). */
    pub fn handle_stat_modifier(&mut self, unit_mod: u32, kind: usize, mut amount: f32, apply: bool) {
        let m = &mut self.mods[unit_mod as usize][kind];
        match kind {
            BASE_VALUE | TOTAL_VALUE => *m += if apply { amount } else { -amount },
            _ => {
                if amount <= -100.0 {
                    amount = -200.0;
                }
                let val = (100.0 + amount) / 100.0;
                *m *= if apply { val } else { 1.0 / val };
            }
        }
    }

    /** @brief `HandleBaseModValue`. */
    fn handle_base_mod(&mut self, group: usize, kind: usize, mut amount: f32, apply: bool) {
        let m = &mut self.base_mods[group][kind];
        if kind == FLAT_MOD {
            *m += if apply { amount } else { -amount };
        } else {
            if amount <= -100.0 {
                amount = -200.0;
            }
            let val = (100.0 + amount) / 100.0;
            *m *= if apply { val } else { 1.0 / val };
        }
    }

    /** @brief `HandleAttackPowerModifier`. */
    fn handle_ap(&mut self, index: usize, kind: u8, amount: f32, apply: bool) {
        let a = &mut self.ap[index];
        match kind {
            0 => a.positive += if apply { amount } else { -amount },
            1 => a.negative += if apply { amount } else { -amount },
            _ => apply_percent_var(&mut a.multiplier, amount, apply),
        }
    }

    /** @brief `ApplyAttackTimePercentMod` (field part and the speed factor). */
    fn apply_attack_time_pct(&mut self, fs: &mut dyn FieldStore, att: usize, val: f32, apply: bool) {
        let idx = f::UNIT_FIELD_BASEATTACKTIME + att as u16;
        if val > 0.0 {
            apply_percent_var(&mut self.attack_speed_pct[att], val, !apply);
            apply_percent_field(fs, idx, val, !apply);
        } else {
            apply_percent_var(&mut self.attack_speed_pct[att], -val, apply);
            apply_percent_field(fs, idx, -val, apply);
        }
    }

    /** @brief `SetAttackTime`: base time scaled by the current speed factor. */
    fn set_attack_time(&self, fs: &mut dyn FieldStore, att: usize, val: u32) {
        fs.set_f32(f::UNIT_FIELD_BASEATTACKTIME + att as u16, val as f32 * self.attack_speed_pct[att]);
    }

    /** @brief `GetAttackTime`. */
    fn attack_time(&self, fs: &dyn FieldStore, att: usize) -> u32 {
        (fs.get_f32(f::UNIT_FIELD_BASEATTACKTIME + att as u16) / self.attack_speed_pct[att]) as u32
    }

    /** @brief `InitStatsForLevel` (fields and modifier bases; skills and auras come after). */
    #[allow(clippy::too_many_arguments)]
    pub fn init_for_level(
        &mut self,
        fs: &mut dyn FieldStore,
        stats: [u32; 5],
        base_health: u32,
        base_mana: u32,
        next_level_xp: u32,
        power_type: u32,
    ) {
        fs.set(0x02cd /* PLAYER_NEXT_LEVEL_XP */, next_level_xp);
        fs.set(f::UNIT_FIELD_AURASTATE, 0);
        fs.set_f32(f::UNIT_MOD_CAST_SPEED, 1.0);
        for i in 0..5 {
            self.create_stats[i] = stats[i] as f32;
        }
        for (i, &v) in stats.iter().enumerate() {
            set_stat_i32(fs, f::UNIT_FIELD_STAT0 + i as u16, v as i32);
        }
        fs.set(f::UNIT_FIELD_BASE_HEALTH, base_health);
        fs.set(f::UNIT_FIELD_BASE_MANA, base_mana);
        set_stat_i32(fs, f::UNIT_FIELD_RESISTANCES, (self.create_stats[1] * 2.0) as i32);
        for i in 0..5u16 {
            fs.set_f32(f::PLAYER_FIELD_POSSTAT0 + i, 0.0);
            fs.set_f32(f::PLAYER_FIELD_NEGSTAT0 + i, 0.0);
        }
        for i in 0..7u16 {
            fs.set(f::PLAYER_FIELD_MOD_DAMAGE_DONE_NEG + i, 0);
            fs.set(f::PLAYER_FIELD_MOD_DAMAGE_DONE_POS + i, 0);
            fs.set_f32(f::PLAYER_FIELD_MOD_DAMAGE_DONE_PCT + i, 1.0);
        }
        for t in 0..3u16 {
            fs.set_f32(f::UNIT_FIELD_BASEATTACKTIME + t, 2000.0);
        }
        for i in [
            f::UNIT_FIELD_MINDAMAGE,
            f::UNIT_FIELD_MAXDAMAGE,
            f::UNIT_FIELD_MINOFFHANDDAMAGE,
            f::UNIT_FIELD_MAXOFFHANDDAMAGE,
            f::UNIT_FIELD_MINRANGEDDAMAGE,
            f::UNIT_FIELD_MAXRANGEDDAMAGE,
        ] {
            fs.set_f32(i, 0.0);
        }
        fs.set(f::UNIT_FIELD_ATTACK_POWER, 0);
        fs.set(f::UNIT_FIELD_ATTACK_POWER_MODS, 0);
        fs.set_f32(f::UNIT_FIELD_ATTACK_POWER_MULTIPLIER, 0.0);
        fs.set(f::UNIT_FIELD_RANGED_ATTACK_POWER, 0);
        fs.set(f::UNIT_FIELD_RANGED_ATTACK_POWER_MODS, 0);
        fs.set_f32(f::UNIT_FIELD_RANGED_ATTACK_POWER_MULTIPLIER, 0.0);
        for i in [
            f::PLAYER_CRIT_PERCENTAGE,
            f::PLAYER_RANGED_CRIT_PERCENTAGE,
            f::PLAYER_PARRY_PERCENTAGE,
            f::PLAYER_BLOCK_PERCENTAGE,
            f::PLAYER_DODGE_PERCENTAGE,
        ] {
            fs.set_f32(i, 0.0);
        }
        set_stat_i32(fs, f::UNIT_FIELD_RESISTANCES, (self.create_stats[1] * 2.0) as i32);
        fs.set_f32(f::PLAYER_FIELD_RES_BUFF_MODS_POSITIVE, 0.0);
        fs.set_f32(f::PLAYER_FIELD_RES_BUFF_MODS_NEGATIVE, 0.0);
        for i in 1..7u16 {
            fs.set(f::UNIT_FIELD_RESISTANCES + i, 0);
            fs.set_f32(f::PLAYER_FIELD_RES_BUFF_MODS_POSITIVE + i, 0.0);
            fs.set_f32(f::PLAYER_FIELD_RES_BUFF_MODS_NEGATIVE + i, 0.0);
        }
        for i in 0..7u16 {
            fs.set(f::UNIT_FIELD_POWER_COST_MODIFIER + i, 0);
            fs.set_f32(f::UNIT_FIELD_POWER_COST_MULTIPLIER + i, 0.0);
        }
        // InitDataForForm (no form at this point): regular attack times (no weapons yet), class power type.
        let bytes0 = fs.get(f::UNIT_FIELD_BYTES_0);
        if (bytes0 >> 24) != power_type {
            self.set_power_type(fs, power_type);
        }
        // UpdateAttackPowerAndDamage is a no-op while stats cannot be modified.
        for p in 0..5u16 {
            let max = self.create_power(fs, p as u32);
            self.set_max_power(fs, p, max);
        }
        fs.set(f::UNIT_FIELD_MAXHEALTH, base_health);
        let health = fs.get(f::UNIT_FIELD_HEALTH);
        if base_health < health {
            fs.set(f::UNIT_FIELD_HEALTH, base_health);
        }
        // cleanup mounted state, unit flags, player flags, bytes 1 stealth flags, field bytes 2
        fs.set(0x0085 /* UNIT_FIELD_MOUNTDISPLAYID */, 0);
        const REMOVE_UNIT_FLAGS: u32 = 0x0000_0002 // SPAWNING
            | 0x0000_0004 // DISABLE_MOVE
            | 0x0000_0080 // NOT_ATTACKABLE_1
            | 0x0000_0100 // IMMUNE_TO_PLAYER
            | 0x0000_0200 // IMMUNE_TO_NPC
            | 0x0000_0400 // LOOTING
            | 0x0000_0800 // PET_IN_COMBAT
            | 0x0000_2000 // SILENCED
            | 0x0002_0000 // PACIFIED
            | 0x0004_0000 // STUNNED
            | 0x0008_0000 // IN_COMBAT
            | 0x0020_0000 // DISARMED
            | 0x0040_0000 // CONFUSED
            | 0x0080_0000 // FLEEING
            | 0x0200_0000 // NOT_SELECTABLE
            | 0x0400_0000 // SKINNABLE
            | 0x8000_0000 // IMMUNE
            | 0x0800_0000 // AURAS_VISIBLE
            | 0x0010_0000; // TAXI_FLIGHT
        let flags = fs.get(f::UNIT_FIELD_FLAGS);
        fs.set(f::UNIT_FIELD_FLAGS, (flags & !REMOVE_UNIT_FLAGS) | 0x0000_0008);
        fs.set(f::PLAYER_FIELD_BYTES2, 0);
        // health and mana/energy to maximum, rage capped, focus and happiness 0
        let max_health = fs.get(f::UNIT_FIELD_MAXHEALTH);
        fs.set(f::UNIT_FIELD_HEALTH, max_health);
        let max_mana = fs.get(f::UNIT_FIELD_MAXPOWER1);
        fs.set(f::UNIT_FIELD_POWER1, max_mana);
        let max_energy = fs.get(f::UNIT_FIELD_MAXPOWER1 + 3);
        fs.set(f::UNIT_FIELD_POWER1 + 3, max_energy);
        if fs.get(f::UNIT_FIELD_POWER1 + 1) > fs.get(f::UNIT_FIELD_MAXPOWER1 + 1) {
            let m = fs.get(f::UNIT_FIELD_MAXPOWER1 + 1);
            fs.set(f::UNIT_FIELD_POWER1 + 1, m);
        }
        fs.set(f::UNIT_FIELD_POWER1 + 2, 0);
        fs.set(f::UNIT_FIELD_POWER1 + 4, 0);
    }

    /** @brief `GetCreatePowers`. */
    fn create_power(&self, fs: &dyn FieldStore, power: u32) -> u32 {
        match power {
            0 => fs.get(f::UNIT_FIELD_BASE_MANA),
            1 => 1000,
            3 => 100,
            _ => 0,
        }
    }

    /** @brief `SetMaxPower`: also lowers the current value. */
    fn set_max_power(&self, fs: &mut dyn FieldStore, power: u16, val: u32) {
        let cur = fs.get(f::UNIT_FIELD_POWER1 + power);
        set_stat_i32(fs, f::UNIT_FIELD_MAXPOWER1 + power, val as i32);
        if val < cur {
            fs.set(f::UNIT_FIELD_POWER1 + power, val);
        }
    }

    /** @brief `SetPowerType`. */
    pub fn set_power_type(&self, fs: &mut dyn FieldStore, power: u32) {
        let b = fs.get(f::UNIT_FIELD_BYTES_0);
        fs.set(f::UNIT_FIELD_BYTES_0, (b & 0x00FF_FFFF) | (power << 24));
        match power {
            1 | 3 => {
                let max = self.create_power(fs, power);
                self.set_max_power(fs, power as u16, max);
                fs.set(f::UNIT_FIELD_POWER1 + power as u16, 0);
            }
            _ => {}
        }
    }

    /** @brief Applies or removes one aura modifier (the C++ `Aura::ApplyModifier` handler for its type). */
    pub fn handle_aura(&mut self, fs: &mut dyn FieldStore, spells: &SpellStore, ev: &AuraEvent) {
        let a = &ev.aura;
        let apply = ev.apply;
        if ev.script_cast_speed {
            cast_time_percent_mod(fs, a.amount, apply);
            return;
        }
        let Some(sp) = spells.get(ev.spell) else { return };
        let idx = self.auras.iter().position(|t| t.serial == ev.serial && t.eff == a.eff);
        if apply {
            if idx.is_some_and(|i| self.auras[i].applied) {
                return;
            }
            let t = TrackedAura {
                serial: ev.serial,
                eff: a.eff,
                spell: ev.spell,
                aura_type: a.aura_type,
                amount: a.amount,
                misc: a.misc,
                cast_item: ev.cast_item,
                applied: true,
            };
            match idx {
                Some(i) => self.auras[i] = t,
                None => self.auras.push(t),
            }
        } else {
            match idx {
                Some(i) if self.auras[i].applied => {}
                _ => return,
            }
        }
        let i = self.auras.iter().position(|t| t.serial == ev.serial && t.eff == a.eff).unwrap_or(0);
        let amount = a.amount;
        let misc = a.misc;
        let mut keep_applied = apply;
        match a.aura_type {
            SPELL_AURA_MOD_STAT => {
                if (-2..=4).contains(&misc) {
                    for s in 0..5 {
                        if misc < 0 || misc == s {
                            self.handle_stat_modifier(UNIT_MOD_STAT_START + s as u32, TOTAL_VALUE, amount as f32, apply);
                            stat_buff_mod(fs, s as u16, amount as f32, apply);
                        }
                    }
                }
            }
            SPELL_AURA_MOD_PERCENT_STAT => {
                if (-1..=4).contains(&misc) {
                    for s in 0..5 {
                        if misc == s || misc == -1 {
                            self.handle_stat_modifier(UNIT_MOD_STAT_START + s as u32, BASE_PCT, amount as f32, apply);
                        }
                    }
                }
            }
            SPELL_AURA_MOD_TOTAL_STAT_PERCENTAGE => {
                if (-1..=4).contains(&misc) {
                    for s in 0..5 {
                        if misc == s || misc == -1 {
                            self.handle_stat_modifier(UNIT_MOD_STAT_START + s as u32, TOTAL_PCT, amount as f32, apply);
                            apply_percent_field(fs, f::PLAYER_FIELD_POSSTAT0 + s as u16, amount as f32, apply);
                            apply_percent_field(fs, f::PLAYER_FIELD_NEGSTAT0 + s as u16, amount as f32, apply);
                        }
                    }
                }
            }
            SPELL_AURA_MOD_RESISTANCE => {
                if amount != 0 {
                    let weapon_ok = sp.equipped_item_class != 2
                        || self.weapon(fs, BASE_ATTACK, true, true).is_some_and(|w| w.fits(sp));
                    if !weapon_ok {
                        keep_applied = !apply;
                    } else {
                        for s in 0..7u32 {
                            if misc & (1 << s) != 0 {
                                self.handle_stat_modifier(UNIT_MOD_RESISTANCE_START + s, TOTAL_VALUE, amount as f32, apply);
                                res_buff_mod(fs, s as u16, amount > 0, amount as f32, apply);
                            }
                        }
                    }
                }
            }
            SPELL_AURA_MOD_RESISTANCE_EXCLUSIVE => {
                if amount != 0 {
                    for s in 0..7u32 {
                        if misc & (1 << s) == 0 {
                            continue;
                        }
                        let (mut bonus, mut malus) = (0, 0);
                        for t in &self.auras {
                            if t.aura_type != a.aura_type || (t.serial == ev.serial && t.eff == a.eff) || t.misc & (1 << s) == 0 {
                                continue;
                            }
                            if t.amount > bonus {
                                bonus = t.amount;
                            } else if t.amount < malus {
                                malus = t.amount;
                            }
                        }
                        let um = UNIT_MOD_RESISTANCE_START + s;
                        if amount > bonus {
                            self.handle_stat_modifier(um, TOTAL_VALUE, (if apply { bonus } else { amount }) as f32, false);
                            self.handle_stat_modifier(um, TOTAL_VALUE, (if apply { amount } else { bonus }) as f32, true);
                            res_buff_mod(fs, s as u16, true, (if apply { bonus } else { amount }) as f32, false);
                            res_buff_mod(fs, s as u16, true, (if apply { amount } else { bonus }) as f32, true);
                        } else if amount < malus {
                            self.handle_stat_modifier(um, TOTAL_VALUE, (if apply { malus } else { amount }) as f32, false);
                            self.handle_stat_modifier(um, TOTAL_VALUE, (if apply { amount } else { malus }) as f32, true);
                            res_buff_mod(fs, s as u16, false, (if apply { malus } else { amount }) as f32, false);
                            res_buff_mod(fs, s as u16, false, (if apply { amount } else { malus }) as f32, true);
                        }
                    }
                }
            }
            SPELL_AURA_MOD_BASE_RESISTANCE_PCT => {
                if amount != 0 {
                    for s in 0..7u32 {
                        if misc & (1 << s) != 0 {
                            self.handle_stat_modifier(UNIT_MOD_RESISTANCE_START + s, BASE_PCT, amount as f32, apply);
                        }
                    }
                }
            }
            SPELL_AURA_MOD_RESISTANCE_PCT => {
                if amount != 0 {
                    for s in 0..7u32 {
                        if misc & (1 << s) != 0 {
                            self.handle_stat_modifier(UNIT_MOD_RESISTANCE_START + s, TOTAL_PCT, amount as f32, apply);
                            apply_percent_field(fs, f::PLAYER_FIELD_RES_BUFF_MODS_POSITIVE + s as u16, amount as f32, apply);
                            apply_percent_field(fs, f::PLAYER_FIELD_RES_BUFF_MODS_NEGATIVE + s as u16, amount as f32, apply);
                        }
                    }
                }
            }
            SPELL_AURA_MOD_INCREASE_HEALTH => {
                // The special cases (temporary bonus, Last Stand, bear form, BWL trinket) also only change
                // TOTAL_VALUE plus current health, which UpdateAllStats and the saved health settle at login.
                self.handle_stat_modifier(UNIT_MOD_HEALTH, TOTAL_VALUE, amount as f32, apply);
            }
            SPELL_AURA_MOD_INCREASE_HEALTH_PERCENT => {
                self.handle_stat_modifier(UNIT_MOD_HEALTH, TOTAL_PCT, amount as f32, apply);
            }
            SPELL_AURA_MOD_INCREASE_ENERGY => {
                if (0..5).contains(&misc) {
                    self.handle_stat_modifier(UNIT_MOD_POWER_START + misc as u32, TOTAL_VALUE, amount as f32, apply);
                }
            }
            SPELL_AURA_MOD_ATTACK_POWER => {
                self.handle_ap(0, if a.positive { 0 } else { 1 }, amount as f32, apply);
            }
            SPELL_AURA_MOD_RANGED_ATTACK_POWER => {
                if self.class_mask() & CLASSMASK_WAND_USERS == 0 {
                    self.handle_ap(1, if a.positive { 0 } else { 1 }, amount as f32, apply);
                }
            }
            SPELL_AURA_MOD_ATTACK_POWER_AREA => {
                self.handle_ap(0, if a.positive { 0 } else { 1 }, amount as f32, apply);
                self.handle_ap(1, if a.positive { 0 } else { 1 }, amount as f32, apply);
            }
            SPELL_AURA_MOD_ATTACK_POWER_PCT => self.handle_ap(0, 2, amount as f32, apply),
            SPELL_AURA_MOD_RANGED_ATTACK_POWER_PCT => {
                if self.class_mask() & CLASSMASK_WAND_USERS == 0 {
                    self.handle_ap(1, 2, amount as f32, apply);
                }
            }
            SPELL_AURA_MOD_ATTACK_POWER_PERCENT_AREA => {
                self.handle_ap(0, 2, amount as f32, apply);
                self.handle_ap(1, 2, amount as f32, apply);
            }
            SPELL_AURA_MOD_CRIT_PERCENT => {
                if sp.equipped_item_class == -1 {
                    self.handle_base_mod(CRIT_PERCENTAGE, FLAT_MOD, amount as f32, apply);
                    self.handle_base_mod(RANGED_CRIT_PERCENTAGE, FLAT_MOD, amount as f32, apply);
                } else {
                    // whether it really applies is decided per weapon
                    self.auras[i].applied = !self.auras[i].applied;
                    for att in 0..3 {
                        if let Some(w) = self.weapon(fs, att, true, false) {
                            self.weapon_crit_mod(fs, spells, w, att, i, apply);
                        }
                    }
                    return;
                }
            }
            SPELL_AURA_MOD_DAMAGE_DONE => {
                for att in 0..3 {
                    if let Some(w) = self.weapon(fs, att, true, false) {
                        self.weapon_damage_mod(spells, w, att, i, apply);
                    }
                }
                if misc & SPELL_SCHOOL_MASK_NORMAL != 0 {
                    if sp.equipped_item_class == -1 {
                        self.handle_stat_modifier(UNIT_MOD_DAMAGE_PHYSICAL, TOTAL_VALUE, amount as f32, apply);
                    }
                    let field = if a.positive { f::PLAYER_FIELD_MOD_DAMAGE_DONE_POS } else { f::PLAYER_FIELD_MOD_DAMAGE_DONE_NEG };
                    apply_mod_u32(fs, field, amount, apply);
                }
                if misc & SPELL_SCHOOL_MASK_MAGIC != 0
                    && sp.equipped_item_class == -1
                    && sp.equipped_item_inventory_type_mask == 0
                {
                    let base = if a.positive { f::PLAYER_FIELD_MOD_DAMAGE_DONE_POS } else { f::PLAYER_FIELD_MOD_DAMAGE_DONE_NEG };
                    for s in 1..7u16 {
                        if misc & (1 << s) != 0 {
                            apply_mod_u32(fs, base + s, amount, apply);
                        }
                    }
                }
            }
            SPELL_AURA_MOD_DAMAGE_PERCENT_DONE => {
                if fs.get(f::UNIT_FIELD_FLAGS) & UNIT_FLAG_DISARMED == 0 {
                    for att in 0..3 {
                        if let Some(w) = self.weapon(fs, att, true, false) {
                            self.weapon_damage_mod(spells, w, att, i, apply);
                        }
                    }
                }
                if misc & SPELL_SCHOOL_MASK_NORMAL != 0 && sp.equipped_item_class == -1 {
                    for um in [UNIT_MOD_DAMAGE_MAINHAND, UNIT_MOD_DAMAGE_OFFHAND, UNIT_MOD_DAMAGE_RANGED] {
                        self.handle_stat_modifier(um, TOTAL_PCT, amount as f32, apply);
                    }
                    apply_signed_float(fs, f::PLAYER_FIELD_MOD_DAMAGE_DONE_PCT, amount as f32 / 100.0, apply);
                }
                if misc & SPELL_SCHOOL_MASK_MAGIC != 0
                    && sp.equipped_item_class == -1
                    && sp.equipped_item_inventory_type_mask == 0
                {
                    for s in 1..7u16 {
                        apply_signed_float(fs, f::PLAYER_FIELD_MOD_DAMAGE_DONE_PCT + s, amount as f32 / 100.0, apply);
                    }
                }
            }
            SPELL_AURA_MOD_OFFHAND_DAMAGE_PCT => {
                self.handle_stat_modifier(UNIT_MOD_DAMAGE_OFFHAND, TOTAL_PCT, amount as f32, apply);
            }
            SPELL_AURA_MOD_MELEE_HASTE => {
                self.apply_attack_time_pct(fs, BASE_ATTACK, amount as f32, apply);
                self.apply_attack_time_pct(fs, OFF_ATTACK, amount as f32, apply);
            }
            SPELL_AURA_MOD_RANGED_HASTE => self.apply_attack_time_pct(fs, RANGED_ATTACK, amount as f32, apply),
            SPELL_AURA_MOD_RANGED_AMMO_HASTE => {
                let ammo_weapon = self.weapons[RANGED_ATTACK].is_some_and(|w| w.ammo_type != 0);
                if !ammo_weapon && apply {
                    keep_applied = false;
                } else {
                    self.apply_attack_time_pct(fs, RANGED_ATTACK, amount as f32, apply);
                }
            }
            SPELL_AURA_MOD_SHIELD_BLOCKVALUE => self.handle_base_mod(SHIELD_BLOCK_VALUE, FLAT_MOD, amount as f32, apply),
            SPELL_AURA_MOD_SHIELD_BLOCKVALUE_PCT => self.handle_base_mod(SHIELD_BLOCK_VALUE, PCT_MOD, amount as f32, apply),
            SPELL_AURA_MOD_SKILL | SPELL_AURA_MOD_SKILL_TALENT => {
                let skill = sp.effect_misc_value[a.eff] as u16 as u32;
                if self.skills.contains_key(&skill) {
                    let permanent = a.aura_type == SPELL_AURA_MOD_SKILL_TALENT;
                    let diff = if apply { amount as i16 } else { (amount as i16).wrapping_neg() };
                    let e = self.skill_aura_bonus.entry(skill).or_default();
                    if permanent {
                        e.1 = e.1.wrapping_add(diff);
                    } else {
                        e.0 = e.0.wrapping_add(diff);
                    }
                } else {
                    keep_applied = !apply;
                }
            }
            SPELL_AURA_MOD_CASTING_SPEED_NOT_STACK => cast_time_percent_mod(fs, amount, apply),
            SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT => {
                for school in 0..7u16 {
                    if misc & (1 << school) != 0 {
                        apply_signed_float(fs, f::UNIT_FIELD_POWER_COST_MULTIPLIER + school, amount as f32 / 100.0, apply);
                    }
                }
            }
            SPELL_AURA_MOD_POWER_COST_SCHOOL => {
                for school in 0..7u16 {
                    if misc & (1 << school) != 0 {
                        let idx = f::UNIT_FIELD_POWER_COST_MODIFIER + school;
                        let cur = fs.get(idx) as i32;
                        fs.set(idx, cur.wrapping_add(if apply { amount } else { -amount }) as u32);
                    }
                }
            }
            SPELL_AURA_MOD_SHAPESHIFT => {
                self.form = if apply { misc as u32 } else { 0 };
                // Stances keep only the rage Tactical Mastery allows (override class scripts 831-835).
                if apply && matches!(misc, 0x11..=0x13) {
                    let keep = self
                        .auras
                        .iter()
                        .filter(|t| t.applied && t.aura_type == SPELL_AURA_OVERRIDE_CLASS_SCRIPTS)
                        .find_map(|t| (831..=835).contains(&t.misc).then(|| (t.misc as u32 - 830) * 50))
                        .unwrap_or(0);
                    let rage = f::UNIT_FIELD_POWER1 + 1;
                    if fs.get(rage) > keep {
                        fs.set(rage, keep);
                    }
                }
            }
            _ => {}
        }
        if let Some(t) = self.auras.get_mut(i) {
            t.applied = keep_applied;
        }
        if !apply {
            self.auras.retain(|t| !(t.serial == ev.serial && t.eff == a.eff));
        }
        // spell_spirit_armor::OnAfterApply runs UpdateArmor after each of its effects.
        if sp.script_name == "spell_spirit_armor" {
            self.update_armor(fs);
        }
    }

    /** @brief `_ApplyWeaponDependentAuraCritMod`. */
    fn weapon_crit_mod(&mut self, fs: &dyn FieldStore, spells: &SpellStore, w: EquippedItem, att: usize, i: usize, apply: bool) {
        let t = self.auras[i].clone();
        let Some(sp) = spells.get(t.spell) else { return };
        if sp.equipped_item_class == -1 {
            return;
        }
        if t.cast_item != 0 && t.cast_item != w.guid {
            return;
        }
        if t.cast_item == 0 && att == OFF_ATTACK {
            return;
        }
        if t.applied == apply {
            return;
        }
        if apply && (w.broken || !self.can_use_weapon(fs, att)) {
            return;
        }
        let group = if att == RANGED_ATTACK { RANGED_CRIT_PERCENTAGE } else { CRIT_PERCENTAGE };
        if w.fits(sp) {
            self.handle_base_mod(group, FLAT_MOD, t.amount as f32, apply);
            self.auras[i].applied = apply;
        }
    }

    /** @brief `_ApplyWeaponDependentAuraDamageMod`. */
    fn weapon_damage_mod(&mut self, spells: &SpellStore, w: EquippedItem, att: usize, i: usize, apply: bool) {
        let t = self.auras[i].clone();
        let Some(sp) = spells.get(t.spell) else { return };
        if t.misc & SPELL_SCHOOL_MASK_NORMAL == 0 && self.class_mask() & CLASSMASK_WAND_USERS == 0 {
            return;
        }
        if sp.equipped_item_class == -1 {
            return;
        }
        let um = [UNIT_MOD_DAMAGE_MAINHAND, UNIT_MOD_DAMAGE_OFFHAND, UNIT_MOD_DAMAGE_RANGED][att];
        let kind = match t.aura_type {
            SPELL_AURA_MOD_DAMAGE_DONE => TOTAL_VALUE,
            SPELL_AURA_MOD_DAMAGE_PERCENT_DONE => TOTAL_PCT,
            _ => return,
        };
        if w.fits(sp) {
            self.handle_stat_modifier(um, kind, t.amount as f32, apply);
        }
    }

    /** @brief `_ApplyWeaponDependentAuraMods` for one weapon (crit, flat and percent damage, resistance). */
    pub fn apply_weapon_dependent_auras(&mut self, fs: &mut dyn FieldStore, spells: &SpellStore, w: EquippedItem, att: usize) {
        if !self.can_use_weapon(fs, att) {
            return;
        }
        for ty in [SPELL_AURA_MOD_CRIT_PERCENT, SPELL_AURA_MOD_DAMAGE_DONE, SPELL_AURA_MOD_DAMAGE_PERCENT_DONE] {
            let list: Vec<usize> = (0..self.auras.len()).filter(|&k| self.auras[k].aura_type == ty).collect();
            for k in list {
                if ty == SPELL_AURA_MOD_CRIT_PERCENT {
                    self.weapon_crit_mod(fs, spells, w, att, k, true);
                } else {
                    self.weapon_damage_mod(spells, w, att, k, true);
                }
            }
        }
        if att == BASE_ATTACK {
            let list: Vec<usize> =
                (0..self.auras.len()).filter(|&k| self.auras[k].aura_type == SPELL_AURA_MOD_RESISTANCE).collect();
            for k in list {
                let t = self.auras[k].clone();
                let Some(sp) = spells.get(t.spell) else { continue };
                if sp.equipped_item_class == -1 || t.applied || w.broken || !w.fits(sp) {
                    continue;
                }
                for s in 0..7u32 {
                    if t.misc & (1 << s) != 0 && t.amount != 0 {
                        self.handle_stat_modifier(UNIT_MOD_RESISTANCE_START + s, TOTAL_VALUE, t.amount as f32, true);
                        res_buff_mod(fs, s as u16, t.amount > 0, t.amount as f32, true);
                    }
                }
                self.auras[k].applied = true;
            }
        }
    }

    /** @brief `_ApplyItemBonuses` (apply) for an item in an equipment or bag slot. */
    #[allow(clippy::too_many_arguments)]
    pub fn apply_item_bonuses(
        &mut self,
        fs: &mut dyn FieldStore,
        slot: u8,
        item: EquippedItem,
        stats: &[(u32, i32); 10],
        armor: i32,
        block: u32,
        resist: &[i32; 6],
        damage: &[(f32, f32, u32); 5],
        ranged_weapon: bool,
    ) {
        for &(kind, val) in stats {
            let v = val as f32;
            if v == 0.0 {
                continue;
            }
            match kind {
                1 => self.handle_stat_modifier(UNIT_MOD_MANA, BASE_VALUE, v, true),
                2 => self.handle_stat_modifier(UNIT_MOD_HEALTH, BASE_VALUE, v, true),
                3 => {
                    self.handle_stat_modifier(UNIT_MOD_STAT_AGILITY, BASE_VALUE, v, true);
                    stat_buff_mod(fs, 1, v, true);
                }
                4 => {
                    self.handle_stat_modifier(UNIT_MOD_STAT_STRENGTH, BASE_VALUE, v, true);
                    stat_buff_mod(fs, 0, v, true);
                }
                5 => {
                    self.handle_stat_modifier(UNIT_MOD_STAT_INTELLECT, BASE_VALUE, v, true);
                    stat_buff_mod(fs, 3, v, true);
                }
                6 => {
                    self.handle_stat_modifier(UNIT_MOD_STAT_SPIRIT, BASE_VALUE, v, true);
                    stat_buff_mod(fs, 4, v, true);
                }
                7 => {
                    self.handle_stat_modifier(UNIT_MOD_STAT_STAMINA, BASE_VALUE, v, true);
                    stat_buff_mod(fs, 2, v, true);
                }
                _ => {}
            }
        }
        if armor != 0 {
            self.handle_stat_modifier(UNIT_MOD_ARMOR, BASE_VALUE, armor as f32, true);
        }
        if block != 0 {
            self.handle_base_mod(SHIELD_BLOCK_VALUE, FLAT_MOD, block as f32, true);
        }
        for (k, &r) in resist.iter().enumerate() {
            if r != 0 {
                self.handle_stat_modifier(UNIT_MOD_RESISTANCE_HOLY + k as u32, BASE_VALUE, r as f32, true);
            }
        }
        if item.class == 2 {
            let att = if slot == 17 && ranged_weapon {
                RANGED_ATTACK
            } else if slot == 16 {
                OFF_ATTACK
            } else {
                BASE_ATTACK
            };
            for (k, d) in damage.iter().enumerate() {
                if d.1 == 0.0 {
                    break;
                }
                self.weapon_damage[att][k] = [d.0, d.1];
            }
            if !self.can_use_weapon(fs, att) {
                return;
            }
            if item.delay != 0 {
                match slot {
                    17 => self.set_attack_time(fs, RANGED_ATTACK, item.delay),
                    15 => self.set_attack_time(fs, BASE_ATTACK, item.delay),
                    16 => self.set_attack_time(fs, OFF_ATTACK, item.delay),
                    _ => {}
                }
            }
        }
    }

    /** @brief ITEM_ENCHANTMENT_TYPE_STAT (apply): mana, health or a stat, the stats also into the buff fields. */
    pub fn apply_enchant_stat(&mut self, fs: &mut dyn FieldStore, stat: u32, amount: f32) {
        match stat {
            1 => self.handle_stat_modifier(UNIT_MOD_MANA, BASE_VALUE, amount, true),
            2 => self.handle_stat_modifier(UNIT_MOD_HEALTH, BASE_VALUE, amount, true),
            3..=7 => {
                // ITEM_MOD_AGILITY 3, STRENGTH 4, INTELLECT 5, SPIRIT 6, STAMINA 7
                let s = [1u16, 0, 3, 4, 2][(stat - 3) as usize];
                self.handle_stat_modifier(UNIT_MOD_STAT_START + u32::from(s), TOTAL_VALUE, amount, true);
                stat_buff_mod(fs, s, amount, true);
            }
            _ => {}
        }
    }

    /** @brief `Player::GetShieldBlockValue`. */
    pub fn shield_block_value(&self, fs: &dyn FieldStore) -> u32 {
        let v = (self.base_mods[SHIELD_BLOCK_VALUE][FLAT_MOD] + Self::stat(fs, 0) / 20.0 - 1.0)
            * self.base_mods[SHIELD_BLOCK_VALUE][PCT_MOD];
        v.max(0.0) as u32
    }

    /** @brief `_ApplyAmmoBonuses`: average damage of compatible ammo. */
    pub fn set_ammo_dps(&mut self, dps: f32) {
        self.ammo_dps = dps;
    }

    /** @brief `TotalAuraModifier` of the stat-tracked auras of a type (applied ones). */
    pub fn total_aura_modifier(&self, ty: u32) -> i32 {
        // C++ sums every aura of the type in m_modAuras, applied or not.
        self.auras.iter().filter(|t| t.aura_type == ty && t.spell != 2836).map(|t| t.amount).sum()
    }

    /** @brief `UpdateAllCritPercentages` (after a weapon skill gain). */
    pub fn update_crit_percentages(&mut self, fs: &mut dyn FieldStore) {
        self.update_all_crit(fs);
    }

    /** @brief `UpdateDefenseBonusesMod` (after a defense skill gain). */
    pub fn update_defense_bonuses(&self, fs: &mut dyn FieldStore) {
        self.update_block(fs);
        self.update_parry(fs);
        self.update_dodge(fs);
    }

    /** @brief No weapon skill gains in feral forms or tree form. */
    pub fn blocks_weapon_skill_gain(&self) -> bool {
        self.feral() || self.form == 2
    }

    /** @brief The skill a weapon attack trains (`GetProficiencySkill`, unarmed for an empty main hand). */
    pub fn weapon_skill_id(&self, fs: &dyn FieldStore, att: usize) -> Option<u32> {
        match self.weapon(fs, att, true, true) {
            Some(w) => Some(w.weapon_skill()),
            None if att == BASE_ATTACK => Some(SKILL_UNARMED),
            None => None,
        }
    }

    /** @brief `GetModifierValue(UNIT_MOD_DAMAGE_*, TOTAL_PCT)` for an attack type. */
    pub fn damage_total_pct(&self, att: usize) -> f32 {
        let um = [UNIT_MOD_DAMAGE_MAINHAND, UNIT_MOD_DAMAGE_OFFHAND, UNIT_MOD_DAMAGE_RANGED][att.min(2)];
        self.modifier_value(um, TOTAL_PCT)
    }

    /** @brief `Player::UpdateAllStats` (with `CanModifyStats` true). */
    pub fn update_all_stats(&mut self, fs: &mut dyn FieldStore, spells: &SpellStore) {
        for s in 0..5 {
            let v = self.total_stat_value(s);
            set_stat_i32(fs, f::UNIT_FIELD_STAT0 + s as u16, v as i32);
        }
        self.update_attack_power_and_damage(fs, spells, false);
        self.update_attack_power_and_damage(fs, spells, true);
        self.update_armor(fs);
        self.update_max_health(fs);
        for p in 0..5u32 {
            self.update_max_power(fs, p);
        }
        self.update_all_crit(fs);
        self.update_block(fs);
        self.update_parry(fs);
        self.update_dodge(fs);
        self.update_spell_damage_bonus(fs, spells);
        for school in 1..7u32 {
            let um = UNIT_MOD_RESISTANCE_START + school;
            let v = if school == 1 { 0 } else { self.total_resistance(school as usize, um) };
            fs.set(f::UNIT_FIELD_RESISTANCES + school as u16, v as u32);
        }
        self.update_armor(fs);
    }

    fn total_stat_value(&self, s: usize) -> f32 {
        let m = &self.mods[UNIT_MOD_STAT_START as usize + s];
        if m[TOTAL_PCT] <= 0.0 {
            return 0.0;
        }
        let mut v = m[BASE_VALUE] + self.create_stats[s];
        v *= m[BASE_PCT];
        v += m[TOTAL_VALUE];
        v *= m[TOTAL_PCT];
        v
    }

    fn total_resistance(&self, school: usize, um: u32) -> i32 {
        let m = &self.mods[um as usize];
        if m[TOTAL_PCT] <= 0.0 {
            return 0;
        }
        let mut v = self.create_resist[school] as f32;
        let vulnerable = v < 0.0;
        v += m[BASE_VALUE];
        v *= m[BASE_PCT];
        v += m[TOTAL_VALUE];
        v *= m[TOTAL_PCT];
        if v < 0.0 && !vulnerable {
            v = 0.0;
        }
        v as i32
    }

    fn total_aura_mod_value(&self, um: u32) -> f32 {
        let m = &self.mods[um as usize];
        if m[TOTAL_PCT] <= 0.0 {
            return 0.0;
        }
        let mut v = m[BASE_VALUE];
        v *= m[BASE_PCT];
        v += m[TOTAL_VALUE];
        v *= m[TOTAL_PCT];
        v
    }

    fn modifier_value(&self, um: u32, kind: usize) -> f32 {
        let v = self.mods[um as usize][kind];
        if kind == TOTAL_PCT && v <= 0.0 { 0.0 } else { v }
    }

    fn stat(fs: &dyn FieldStore, s: usize) -> f32 {
        fs.get(f::UNIT_FIELD_STAT0 + s as u16) as f32
    }

    /** @brief `Player::UpdateArmor` (dynamic part: agility x 2, intellect-to-armor auras). */
    fn update_armor(&mut self, fs: &mut dyn FieldStore) {
        let mut dynamic = Self::stat(fs, 1) * 2.0;
        let int_armor: Vec<i32> = self
            .auras
            .iter()
            .filter(|t| t.aura_type == SPELL_AURA_MOD_RESISTANCE_OF_STAT_PERCENT && t.applied && t.misc & 1 != 0)
            .map(|t| t.amount)
            .collect();
        for amount in int_armor {
            dynamic += Self::stat(fs, 3) * (amount as f32 * 0.01);
        }
        // Turtle Spirit Armor: a part of the shield's armor per talent rank, shamans only.
        if self.class == 7 {
            for t in self.auras.iter().filter(|t| t.aura_type == SPELL_AURA_DUMMY && t.applied) {
                let pct = match t.spell {
                    45951 => 10.0,
                    45952 => 20.0,
                    45953 => 30.0,
                    _ => continue,
                };
                if let Some(shield) = &self.offhand_item
                    && shield.class == 4
                    && matches!(shield.subclass, 5 | 6)
                {
                    dynamic += (shield.armor as f32 / 100.0 * pct).ceil();
                }
            }
        }
        self.mods[UNIT_MOD_ARMOR as usize][TOTAL_VALUE] += dynamic;
        let v = self.total_resistance(0, UNIT_MOD_ARMOR);
        set_stat_i32(fs, f::UNIT_FIELD_RESISTANCES, v);
        self.mods[UNIT_MOD_ARMOR as usize][TOTAL_VALUE] -= dynamic;
    }

    fn update_max_health(&self, fs: &mut dyn FieldStore) {
        let um = UNIT_MOD_HEALTH;
        let stamina = Self::stat(fs, 2);
        let base_stam = if stamina < 20.0 { stamina } else { 20.0 };
        let bonus = base_stam + (stamina - base_stam) * 10.0;
        let mut v = self.modifier_value(um, BASE_VALUE) + fs.get(f::UNIT_FIELD_BASE_HEALTH) as f32;
        v *= self.modifier_value(um, BASE_PCT);
        v += self.modifier_value(um, TOTAL_VALUE) + bonus;
        v *= self.modifier_value(um, TOTAL_PCT);
        let max = (v as i32).max(1) as u32;
        let health = fs.get(f::UNIT_FIELD_HEALTH);
        fs.set(f::UNIT_FIELD_MAXHEALTH, max);
        if max < health {
            fs.set(f::UNIT_FIELD_HEALTH, max);
        }
    }

    fn update_max_power(&self, fs: &mut dyn FieldStore, power: u32) {
        let um = UNIT_MOD_POWER_START + power;
        let create = self.create_power(fs, power);
        let bonus = if power == 0 && create > 0 {
            let int = Self::stat(fs, 3);
            let base = if int < 20.0 { int } else { 20.0 };
            base + (int - base) * 15.0
        } else {
            0.0
        };
        let mut v = self.modifier_value(um, BASE_VALUE) + create as f32;
        v *= self.modifier_value(um, BASE_PCT);
        v += self.modifier_value(um, TOTAL_VALUE) + bonus;
        v *= self.modifier_value(um, TOTAL_PCT);
        self.set_max_power(fs, power as u16, v as u32);
    }

    /** @brief `Player::UpdateAttackPowerAndDamage`. */
    fn update_attack_power_and_damage(&mut self, fs: &mut dyn FieldStore, spells: &SpellStore, ranged: bool) {
        let level = self.level as f32;
        let (str_, agi) = (Self::stat(fs, 0), Self::stat(fs, 1));
        let val2 = if ranged {
            match self.class {
                CLASS_HUNTER => level * 2.0 + agi * 2.0 - 10.0,
                CLASS_ROGUE | CLASS_WARRIOR => level + agi - 10.0,
                CLASS_DRUID => match self.form {
                    1 | 5 | 8 => 0.0,
                    _ => agi - 10.0,
                },
                _ => agi - 10.0,
            }
        } else {
            match self.class {
                CLASS_WARRIOR | CLASS_PALADIN => level * 3.0 + str_ * 2.0 - 20.0,
                CLASS_ROGUE => level * 2.0 + str_ + agi - 20.0,
                CLASS_HUNTER => {
                    let mut v = level * 2.0 + str_ + agi - 20.0;
                    let ranks = [(19168, 0.20f32), (19180, 0.40), (19181, 0.60), (24296, 0.80), (24297, 1.00)];
                    let mut pct = 0.0f32;
                    for (spell, p) in ranks {
                        if self.auras.iter().any(|t| t.spell == spell) && p > pct {
                            pct = p;
                        }
                    }
                    if pct > 0.0 {
                        v += agi * pct;
                    }
                    v
                }
                CLASS_SHAMAN => level * 2.0 + str_ * 2.0 - 20.0,
                CLASS_DRUID => {
                    let mut mult = 0.0f32;
                    if matches!(self.form, 1 | 5 | 8)
                        && let Some(t) = self.auras.iter().find(|t| {
                            t.aura_type == SPELL_AURA_DUMMY && spells.get(t.spell).is_some_and(|s| s.spell_icon_id == 1563)
                        })
                    {
                        mult = t.amount as f32 / 100.0;
                    }
                    match self.form {
                        1 => self.level as f32 * mult + str_ * 2.0 + agi - 20.0,
                        5 | 8 => self.level as f32 * mult + str_ * 2.0 - 20.0,
                        _ => str_ * 2.0 - 20.0,
                    }
                }
                CLASS_MAGE | CLASS_PRIEST | CLASS_WARLOCK => str_ - 10.0,
                _ => 0.0,
            }
        };
        let i = usize::from(ranged);
        let (idx, idx_mod, idx_mult) = if ranged {
            (f::UNIT_FIELD_RANGED_ATTACK_POWER, f::UNIT_FIELD_RANGED_ATTACK_POWER_MODS, f::UNIT_FIELD_RANGED_ATTACK_POWER_MULTIPLIER)
        } else {
            (f::UNIT_FIELD_ATTACK_POWER, f::UNIT_FIELD_ATTACK_POWER_MODS, f::UNIT_FIELD_ATTACK_POWER_MULTIPLIER)
        };
        fs.set(idx, (val2 as i32) as u32);
        let pos = self.ap[i].positive as i16 as u16 as u32;
        let neg = self.ap[i].negative as i16 as u16 as u32;
        fs.set(idx_mod, pos | (neg << 16));
        fs.set_f32(idx_mult, self.ap[i].multiplier.max(0.0) - 1.0);
        if ranged {
            self.update_damage(fs, RANGED_ATTACK);
        } else {
            self.update_damage(fs, BASE_ATTACK);
            if self.can_dual_wield && self.weapon(fs, OFF_ATTACK, true, true).is_some() {
                self.update_damage(fs, OFF_ATTACK);
            }
        }
    }

    /** @brief `GetTotalAttackPowerValue`: base plus mods times the multiplier, 0 when negative. */
    pub fn total_attack_power(fs: &dyn FieldStore, att: usize) -> f32 {
        let (idx, idx_mod, idx_mult) = if att == RANGED_ATTACK {
            (f::UNIT_FIELD_RANGED_ATTACK_POWER, f::UNIT_FIELD_RANGED_ATTACK_POWER_MODS, f::UNIT_FIELD_RANGED_ATTACK_POWER_MULTIPLIER)
        } else {
            (f::UNIT_FIELD_ATTACK_POWER, f::UNIT_FIELD_ATTACK_POWER_MODS, f::UNIT_FIELD_ATTACK_POWER_MULTIPLIER)
        };
        let m = fs.get(idx_mod);
        let ap = fs.get(idx) as i32 + i32::from(m as u16 as i16) + i32::from((m >> 16) as u16 as i16);
        if ap < 0 {
            return 0.0;
        }
        ap as f32 * (1.0 + fs.get_f32(idx_mult))
    }

    /** @brief `CalculateMinMaxDamage` + `UpdateDamagePhysical`. */
    fn update_damage(&self, fs: &mut dyn FieldStore, att: usize) {
        let (min, max) = self.min_max_damage(fs, att, false);
        let (fmin, fmax) = match att {
            BASE_ATTACK => (f::UNIT_FIELD_MINDAMAGE, f::UNIT_FIELD_MAXDAMAGE),
            OFF_ATTACK => (f::UNIT_FIELD_MINOFFHANDDAMAGE, f::UNIT_FIELD_MAXOFFHANDDAMAGE),
            _ => (f::UNIT_FIELD_MINRANGEDDAMAGE, f::UNIT_FIELD_MAXRANGEDDAMAGE),
        };
        fs.set_f32(fmin, min.max(0.0));
        fs.set_f32(fmax, max.max(0.0));
    }

    /** @brief `GetAPMultiplier`: attack time in seconds, or the normalized speed of the weapon type. */
    fn ap_multiplier(&self, fs: &dyn FieldStore, att: usize, normalized: bool) -> f32 {
        if !normalized {
            return self.attack_time(fs, att) as f32 / 1000.0;
        }
        match self.weapon(fs, att, true, false) {
            None => 2.4,
            Some(w) => match w.inventory_type {
                17 => 3.3,
                15 | 26 | 25 => 2.8,
                _ if w.subclass == 15 => 1.7,
                _ => 2.4,
            },
        }
    }

    /** @brief `Player::CalculateMinMaxDamage` (index 0). */
    pub fn min_max_damage(&self, fs: &dyn FieldStore, att: usize, normalized: bool) -> (f32, f32) {
        let um = [UNIT_MOD_DAMAGE_MAINHAND, UNIT_MOD_DAMAGE_OFFHAND, UNIT_MOD_DAMAGE_RANGED][att];
        let att_speed = self.ap_multiplier(fs, att, normalized) * self.recalc_damage_pct[att];
        let base_value = self.modifier_value(um, BASE_VALUE) + Self::total_attack_power(fs, att) / 14.0 * att_speed;
        let base_pct = self.modifier_value(um, BASE_PCT);
        let mut total_value = self.modifier_value(um, TOTAL_VALUE);
        let total_pct = self.modifier_value(um, TOTAL_PCT);
        let total_phys = self.total_aura_mod_value(UNIT_MOD_DAMAGE_PHYSICAL);
        let has_offhand = att != OFF_ATTACK || self.weapon(fs, OFF_ATTACK, true, true).is_some();
        let (mut wmin, mut wmax) = if has_offhand { (self.weapon_damage[att][0][0], self.weapon_damage[att][0][1]) } else { (0.0, 0.0) };
        if self.feral() {
            let lvl = self.level.min(60) as f32;
            wmin = lvl * 0.85 * att_speed;
            wmax = lvl * 1.25 * att_speed;
            total_value = 0.0;
        } else if !self.can_use_weapon(fs, att) {
            wmin = BASE_MINDAMAGE;
            wmax = BASE_MAXDAMAGE;
            total_value = 0.0;
        } else if att == RANGED_ATTACK {
            wmin += self.ammo_dps * att_speed;
            wmax += self.ammo_dps * att_speed;
        }
        let min = ((base_value + wmin) * base_pct + total_value + total_phys) * total_pct;
        let max = ((base_value + wmax) * base_pct + total_value + total_phys) * total_pct;
        (min, max)
    }

    /** @brief `GetMeleeCritFromAgility` / `GetDodgeFromAgility`. */
    fn agility_rate(&self, fs: &dyn FieldStore, dodge: bool) -> f32 {
        let (l1, l60) = match self.class {
            CLASS_PALADIN | CLASS_SHAMAN | CLASS_DRUID => (4.6f32, 20.0f32),
            CLASS_MAGE => (12.9, 20.0),
            CLASS_ROGUE => if dodge { (1.1, 14.5) } else { (2.2, 29.0) },
            CLASS_HUNTER => if dodge { (1.8, 26.5) } else { (3.5, 53.0) },
            CLASS_PRIEST => (11.0, 20.0),
            CLASS_WARLOCK => (8.4, 20.0),
            CLASS_WARRIOR => (3.9, 20.0),
            _ => return 0.0,
        };
        let level = self.level as f32;
        let classrate = l1 * (60.0 - level) / 59.0 + l60 * (level - 1.0) / 59.0;
        Self::stat(fs, 1) / classrate
    }

    fn class_base_pct(&self) -> f32 {
        match self.class {
            CLASS_DRUID => 0.9,
            CLASS_MAGE => 3.2,
            CLASS_PALADIN => 0.7,
            CLASS_PRIEST => 3.0,
            CLASS_SHAMAN => 1.7,
            CLASS_WARLOCK => 2.0,
            _ => 0.0,
        }
    }

    /** @brief `GetWeaponSkillValue` for a player. */
    pub fn weapon_skill(&self, fs: &dyn FieldStore, att: usize) -> u32 {
        let item = self.weapon(fs, att, true, true);
        if att != BASE_ATTACK && item.is_none() {
            return 0;
        }
        if self.feral() {
            return self.skill_max_for_level();
        }
        let skill = item.map_or(SKILL_UNARMED, |w| w.weapon_skill());
        self.skill_value(skill)
    }

    fn update_all_crit(&mut self, fs: &mut dyn FieldStore) {
        let v = self.agility_rate(fs, false);
        self.base_mods[CRIT_PERCENTAGE][PCT_MOD] = v;
        self.base_mods[RANGED_CRIT_PERCENTAGE][PCT_MOD] = v;
        for (att, group, field) in [
            (BASE_ATTACK, CRIT_PERCENTAGE, f::PLAYER_CRIT_PERCENTAGE),
            (RANGED_ATTACK, RANGED_CRIT_PERCENTAGE, f::PLAYER_RANGED_CRIT_PERCENTAGE),
        ] {
            let mut value = self.base_mods[group][FLAT_MOD] + self.base_mods[group][PCT_MOD];
            value += self.class_base_pct();
            value += (self.weapon_skill(fs, att) as i32 - self.skill_max_for_level() as i32) as f32 * 0.04;
            fs.set_f32(field, value.max(0.0));
        }
    }

    fn defense(&self) -> i32 {
        self.skill_value(SKILL_DEFENSE) as i32 - self.skill_max_for_level() as i32
    }

    fn update_block(&self, fs: &mut dyn FieldStore) {
        let mut value = 0.0f32;
        if self.can_block {
            value = 5.0;
            value += self.defense() as f32 * 0.04;
            value += self.total_aura_modifier(SPELL_AURA_MOD_BLOCK_PERCENT) as f32;
            value = value.max(0.0);
        }
        fs.set_f32(f::PLAYER_BLOCK_PERCENTAGE, value);
    }

    fn update_parry(&self, fs: &mut dyn FieldStore) {
        let mut value = 0.0f32;
        if self.can_parry {
            value = 5.0;
            value += self.defense() as f32 * 0.04;
            value += self.total_aura_modifier(SPELL_AURA_MOD_PARRY_PERCENT) as f32;
            value = value.max(0.0);
        }
        fs.set_f32(f::PLAYER_PARRY_PERCENTAGE, value);
    }

    fn update_dodge(&self, fs: &mut dyn FieldStore) {
        let mut value = self.class_base_pct();
        value += self.agility_rate(fs, true);
        value += self.defense() as f32 * 0.04;
        value += self.total_aura_modifier(SPELL_AURA_MOD_DODGE_PERCENT) as f32;
        fs.set_f32(f::PLAYER_DODGE_PERCENTAGE, value.max(0.0));
    }

    /** @brief `UpdateSpellDamageAndHealingBonus`: advertised spell damage per magic school. */
    fn update_spell_damage_bonus(&self, fs: &mut dyn FieldStore, spells: &SpellStore) {
        for school in 1..7u16 {
            let mask = 1i32 << school;
            let mut done = 0i32;
            for t in &self.auras {
                let Some(sp) = spells.get(t.spell) else { continue };
                match t.aura_type {
                    SPELL_AURA_MOD_DAMAGE_DONE => {
                        if t.misc & mask != 0 && sp.equipped_item_class == -1 && sp.equipped_item_inventory_type_mask == 0 {
                            done += t.amount;
                        }
                    }
                    SPELL_AURA_MOD_SPELL_DAMAGE_OF_INTELLECT_PERCENT if t.misc & mask != 0 => {
                        done += (Self::stat(fs, 3) * t.amount as f32 / 100.0) as i32;
                    }
                    SPELL_AURA_MOD_SPELL_DAMAGE_OF_STAT_PERCENT if t.misc & mask != 0 => {
                        done += (Self::stat(fs, 4) * t.amount as f32 / 100.0) as i32;
                    }
                    _ => {}
                }
            }
            set_stat_i32(fs, f::PLAYER_FIELD_MOD_DAMAGE_DONE_POS + school, done);
        }
    }
}

/** @brief `ApplyPercentModFloatVar`. */
fn apply_percent_var(var: &mut f32, mut val: f32, apply: bool) {
    if val == -100.0 {
        val = -99.99;
    }
    *var *= if apply { (100.0 + val) / 100.0 } else { 100.0 / (100.0 + val) };
}

/** @brief `Object::ApplyPercentModFloatValue`. */
fn apply_percent_field(fs: &mut dyn FieldStore, index: u16, mut val: f32, apply: bool) {
    if val == -100.0 {
        val = -99.9;
    }
    let cur = fs.get_f32(index);
    fs.set_f32(index, cur * if apply { (100.0 + val) / 100.0 } else { 100.0 / (100.0 + val) });
}

/** @brief `Object::ApplyModSignedFloatValue`. */
fn apply_signed_float(fs: &mut dyn FieldStore, index: u16, val: f32, apply: bool) {
    let cur = fs.get_f32(index);
    fs.set_f32(index, cur + if apply { val } else { -val });
}

/** @brief `Object::ApplyModUInt32Value`: signed add, clamped at 0. */
fn apply_mod_u32(fs: &mut dyn FieldStore, index: u16, val: i32, apply: bool) {
    let cur = fs.get(index) as i32;
    let v = cur.wrapping_add(if apply { val } else { -val }).max(0);
    fs.set(index, v as u32);
}

/** @brief `SetStatInt32Value`: negative becomes 0. */
fn set_stat_i32(fs: &mut dyn FieldStore, index: u16, v: i32) {
    fs.set(index, v.max(0) as u32);
}

/** @brief `ApplyStatBuffMod`: into POSSTAT or NEGSTAT by sign. */
fn stat_buff_mod(fs: &mut dyn FieldStore, stat: u16, val: f32, apply: bool) {
    let idx = if val > 0.0 { f::PLAYER_FIELD_POSSTAT0 + stat } else { f::PLAYER_FIELD_NEGSTAT0 + stat };
    apply_signed_float(fs, idx, val, apply);
}

/** @brief `ApplyResistanceBuffModsMod`. */
fn res_buff_mod(fs: &mut dyn FieldStore, school: u16, positive: bool, val: f32, apply: bool) {
    let idx = if positive { f::PLAYER_FIELD_RES_BUFF_MODS_POSITIVE + school } else { f::PLAYER_FIELD_RES_BUFF_MODS_NEGATIVE + school };
    apply_signed_float(fs, idx, val, apply);
}

/** @brief `Unit::ApplyCastTimePercentMod`. */
fn cast_time_percent_mod(fs: &mut dyn FieldStore, amount: i32, apply: bool) {
    let v = amount as f32;
    let cur = fs.get_f32(f::UNIT_MOD_CAST_SPEED);
    let factor = if v > 0.0 {
        if apply { 100.0 / (100.0 + v) } else { (100.0 + v) / 100.0 }
    } else if apply {
        (100.0 - v) / 100.0
    } else {
        100.0 / (100.0 - v)
    };
    fs.set_f32(f::UNIT_MOD_CAST_SPEED, cur * factor);
}
