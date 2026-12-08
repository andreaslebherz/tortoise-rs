/*!
 * @brief What a white swing does after its damage roll (`AttackerStateUpdate` after `CalculateMeleeDamage`):
 * proc-ex flags of the outcome, weapon and defense skill gains (`UpdateCombatSkills`), rage from dealt and taken
 * damage (`RewardRage`), the victim's parry haste (`DealMeleeDamage`) and the creature daze chance. Pure
 * formulas; the world applies them in the C++ order and draws the rolls.
 */

use crate::melee::{Outcome, SwingResult, VICTIMSTATE_BLOCKS};

pub const PROC_EX_NORMAL_HIT: u32 = 0x0000_0001;
pub const PROC_EX_CRITICAL_HIT: u32 = 0x0000_0002;
pub const PROC_EX_MISS: u32 = 0x0000_0004;
pub const PROC_EX_RESIST: u32 = 0x0000_0008;
pub const PROC_EX_DODGE: u32 = 0x0000_0010;
pub const PROC_EX_PARRY: u32 = 0x0000_0020;
pub const PROC_EX_BLOCK: u32 = 0x0000_0040;
pub const PROC_EX_EVADE: u32 = 0x0000_0080;
pub const PROC_EX_IMMUNE: u32 = 0x0000_0100;

/** @brief Outcomes that train weapon and defense skills. */
pub const SKILL_TRAINING_EX: u32 =
    PROC_EX_NORMAL_HIT | PROC_EX_CRITICAL_HIT | PROC_EX_MISS | PROC_EX_DODGE | PROC_EX_PARRY | PROC_EX_BLOCK | PROC_EX_RESIST;

/** @brief `damageInfo->procEx` of a white swing (absorb not modelled yet). */
pub fn proc_ex(r: &SwingResult) -> u32 {
    match r.outcome {
        Outcome::Immune => PROC_EX_IMMUNE,
        Outcome::Evade => PROC_EX_EVADE,
        Outcome::Miss => PROC_EX_MISS,
        Outcome::Normal | Outcome::Glancing | Outcome::Crushing => PROC_EX_NORMAL_HIT,
        Outcome::Crit => PROC_EX_CRITICAL_HIT,
        Outcome::Parry => PROC_EX_PARRY,
        Outcome::Dodge => PROC_EX_DODGE,
        // A partial block still counts as a hit for the attacker.
        Outcome::Block => {
            PROC_EX_BLOCK | if r.target_state == VICTIMSTATE_BLOCKS { 0 } else { PROC_EX_NORMAL_HIT }
        }
    }
}

/**
 * @brief `Player::RewardRage`: the amount `ModifyPower(POWER_RAGE, ...)` gets (tenths of rage) for dealt
 * (`attacker`) or taken damage, scaled by `Rate.Rage.Income`.
 */
pub fn reward_rage(level: u32, damage: u32, attacker: bool, rate: f32) -> u32 {
    let l = f64::from(level);
    let conversion = ((0.009_110_783_6 * l * l) + 3.225_598_133 * l) as f32 + 4.265_291f32; // C++ 4.2652911f, same float
    let mut add = if attacker { (damage as f32 / conversion) * 7.5 } else { damage as f32 / conversion * 2.5 };
    add *= rate;
    (add * 10.0) as u32
}

/** @brief Inputs of `Player::UpdateCombatSkills`. */
#[derive(Clone, Copy, Debug)]
pub struct SkillGain {
    pub defence: bool,
    pub player_level: u32,
    /** @brief Pure skill value (defense, or the weapon's / unarmed skill). */
    pub value: u32,
    /** @brief The opponent's `GetLevelForTarget(player)`. */
    pub mob_level: u32,
    /** @brief Intellect stat (weapon skill bonus). */
    pub intellect: f32,
}

/**
 * @brief The chance (percent) to gain a point, or None when the skill is at its level cap (then C++ rolls
 * nothing). PvP and feral/tree form exclusions are the caller's.
 */
pub fn combat_skill_chance(g: &SkillGain) -> Option<f32> {
    let max = 5 * g.player_level;
    if max <= g.value {
        return None;
    }
    let diff = max - g.value;
    let mut chance = if g.defence {
        let grey = crate::xp::gray_level(g.player_level);
        let mob = g.mob_level.min(g.player_level + 5);
        let lvldif = (mob as i32 - grey as i32).max(3);
        (3 * lvldif * diff as i32) as f32 / g.player_level as f32
    } else {
        let mut c = if max as f32 * 0.9 > g.value as f32 {
            (max as f32 * 0.9 * 50.0 / g.value as f32).min(100.0)
        } else {
            let mut c = (0.5 - 0.016_896_6 * g.value as f32 * (300.0 / max as f32)
                + 0.015_206_9 * max as f32 * (300.0 / max as f32))
                * 100.0;
            if diff <= 3 {
                c *= 0.5 / (4 - diff) as f32;
            }
            c
        };
        c += (0.02 * g.intellect).min(10.0);
        c
    };
    chance = chance.min(100.0);
    Some(chance)
}

/**
 * @brief Parry haste of the victim's main-hand timer (`DealMeleeDamage`, no off-hand): a timer in
 * (20 %, 60 %] of the attack time drops to 20 %, a longer one loses 40 %. None leaves it.
 */
pub fn parry_haste(timer_ms: i32, attack_time: u32) -> Option<i32> {
    let t = timer_ms as f32;
    let p20 = attack_time as f32 * 0.20;
    let p60 = 3.0 * p20;
    if t > p20 && t <= p60 {
        Some(p20 as u32 as i32)
    } else if t > p60 {
        Some((t - 2.0 * p20) as u32 as i32)
    } else {
        None
    }
}

/** @brief The daze probability (percent) of a creature hitting a player from behind. */
pub fn daze_chance(victim_level: u32, attacker_melee_skill: u32, victim_defense: u32) -> f32 {
    let diff = attacker_melee_skill as f32 - victim_defense as f32;
    let p = if victim_level < 30 { 0.65 * victim_level as f32 + 0.5 + diff * 0.2 } else { 20.0 + diff * 0.2 };
    p.min(40.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief Rage for a level 60 warrior hitting for 500: conversion 230.2, 16.29 rage. */
    fn rage_level_60() {
        assert_eq!(reward_rage(60, 500, true, 1.0), 162);
        assert_eq!(reward_rage(60, 500, false, 1.0), 54);
    }

    #[test]
    /** @brief Skill at cap rolls nothing; low skill always gains. */
    fn skill_chance_bounds() {
        let g = SkillGain { defence: false, player_level: 10, value: 50, mob_level: 10, intellect: 20.0 };
        assert_eq!(combat_skill_chance(&g), None);
        let g = SkillGain { value: 5, ..g };
        assert_eq!(combat_skill_chance(&g), Some(100.0));
    }

    #[test]
    /** @brief A 2.0 s weapon parried with 1.0 s left hastes to 0.4 s; with 1.8 s left to 1.0 s. */
    fn parry_haste_windows() {
        assert_eq!(parry_haste(1000, 2000), Some(400));
        assert_eq!(parry_haste(1800, 2000), Some(1000));
        assert_eq!(parry_haste(300, 2000), None);
    }
}
