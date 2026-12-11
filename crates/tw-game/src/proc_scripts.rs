/*!
 * @brief Aura scripts for procs (spell pipeline slice S8d): `AuraScript::OnProc` of the spell scripts bound by
 * `spell_template.script_name` (scripts/spells/spell_<class>.cpp). A script answers instead of the aura type handler, or
 * returns None to leave it to the handler. Scripts ask the world what they need through `ProcWorld`.
 */

use tw_common::rng::MtRand;

use crate::defines::aura::SPELL_AURA_MOD_CASTING_SPEED_NOT_STACK;
use crate::defines::internal::SPELL_INTERNAL_DIRECT_DAMAGE;
use crate::proc_event::TriggerCheck;
use crate::proc_handler::{ProcAction, ProcAura, ProcContext, ProcHolder, ProcResult, ProcUnit};
use crate::spell::{MAX_EFFECT_INDEX, SpellEntry};

/** @brief What scripts ask the world about the owner, the victim and other units. */
pub trait ProcWorld {
    /** @brief `HasAura(spell)` of the owner, the victim or another unit. */
    fn has_aura(&self, unit: ProcUnit, spell: u32) -> bool;
    /** @brief The victim's GUID (0 without one). */
    fn victim_guid(&self) -> u64;
    /** @brief `Spell::CalculatePowerCost(spell, owner)`. */
    fn power_cost(&self, spell: &SpellEntry) -> u32;
    /** @brief `owner->GetStat(STAT_AGILITY)`. */
    fn owner_agility(&self) -> f32;
    /** @brief `owner->HasInArc(victim)` (the default arc of pi). */
    fn owner_faces_victim(&self) -> bool;
    /** @brief `!owner->HasUnitState(UNIT_STAT_CAN_NOT_REACT)` (not stunned, feared, confused). */
    fn owner_can_react(&self) -> bool;
    /** @brief `GetHealthPercent` of the victim. */
    fn victim_health_pct(&self) -> f32;
    /** @brief `owner->SelectRandomUnfriendlyTarget(victim, radius, false, true, true)`: a random hostile unit in
     * the radius around the owner other than the victim, drawn with the world's `urand`. */
    fn random_enemy_near_owner(&self, radius: f32, rng: &mut MtRand) -> Option<u64>;
    /** @brief `GetHealthPercent` of another unit. */
    fn health_pct(&self, guid: u64) -> f32;
    /** @brief `owner->CalcArmorReducedDamage(unit, 100)`; None for the victim's guid means the victim. */
    fn armor_reduced_100(&self, guid: Option<u64>) -> u32;
}

/** @brief A world without any of the answers (tests and callers that have none). */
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
}

/** @brief `ATTACK_DISTANCE`. */
const ATTACK_DISTANCE: f32 = 5.0;

/** @brief `AuraScript::OnProc` of the holder's script for one aura, if it has one that answers. */
pub fn on_proc(ctx: &ProcContext, h: &ProcHolder, eff: usize, aura: &ProcAura, rng: &mut MtRand, out: &mut Vec<ProcAction>) -> Option<ProcResult> {
    match h.spell.script_name.as_str() {
        "spell_warrior_flurry" => (eff == 1 && aura.aura_type == SPELL_AURA_MOD_CASTING_SPEED_NOT_STACK).then_some(ProcResult::CantTrigger),
        "spell_warrior_blood_drinker" => Some(warrior_blood_drinker(ctx, h, aura, out)),
        "spell_warrior_sweeping_strikes" | "spell_adrift_strikes" => Some(warrior_sweeping_strikes(ctx, h, rng, out)),
        "spell_warrior_retaliation" => Some(warrior_retaliation(ctx, h, out)),
        "spell_priest_book_of_prayer" => Some(priest_book_of_prayer(ctx, h, aura, out)),
        "spell_priest_vampiric_embrace" => Some(priest_vampiric_embrace(ctx, h, aura, out)),
        "spell_priest_shadowguard" => Some(priest_shadowguard(ctx, h, out)),
        "spell_priest_blessed_recovery" => Some(priest_blessed_recovery(ctx, h, aura, out)),
        "spell_priest_elunes_grace" => {
            let mut bp = [0; MAX_EFFECT_INDEX];
            bp[0] = ctx.world.owner_agility() as i32;
            let spell = h.spell.effect_trigger_spell[eff];
            out.push(ProcAction::CastCustom { caster: ProcUnit::Owner, target: ProcUnit::Owner, spell, bp, by_spell: 0, cast_item: 0 });
            Some(ProcResult::Ok)
        }
        _ => None,
    }
}

/** @brief `AuraScript::OnCheckProc` of the aura's script: the check result and the script's new state. */
pub fn on_check_proc(aura_spell: &SpellEntry, q: &crate::proc_event::ProcQuery, state: u32, maps: &crate::spell_maps::SpellMaps) -> Option<(TriggerCheck, Option<u32>)> {
    use crate::defines::proc_ex::PROC_EX_CRITICAL_HIT;
    use crate::defines::proc_flag::PROC_FLAG_DEAL_HELPFUL_SPELL;
    let fail = Some((TriggerCheck::Failed, None));
    match aura_spell.script_name.as_str() {
        // Inspiration: crits of Prayer of Healing, Heal, Flash Heal and Greater Heal.
        "spell_priest_inspiration" => {
            let Some(p) = q.proc_spell else { return fail };
            let heal = p.spell_family_name == SPELLFAMILY_PRIEST && p.spell_family_flags & (0xF << 9) != 0;
            let ok = heal && q.proc_extra & PROC_EX_CRITICAL_HIT != 0 && q.proc_flag & PROC_FLAG_DEAL_HELPFUL_SPELL != 0;
            Some((if ok { TriggerCheck::Ok } else { TriggerCheck::Failed }, None))
        }
        // Book of Prayer: a heal other than the last one (by first rank).
        "spell_priest_book_of_prayer" => {
            let Some(p) = q.proc_spell else { return fail };
            if p.id == BOOK_OF_PRAYER_MANA || q.proc_flag & PROC_FLAG_DEAL_HELPFUL_SPELL == 0 {
                return fail;
            }
            let first = maps.first_in_chain(p.id);
            if first == state {
                return fail;
            }
            Some((TriggerCheck::Ok, Some(first)))
        }
        _ => None,
    }
}

/** @brief `SPELLFAMILY_PRIEST`. */
const SPELLFAMILY_PRIEST: u32 = 6;
/** @brief Book of Prayer's mana return. */
const BOOK_OF_PRAYER_MANA: u32 = 52942;

/** @brief The priest scripts' `CalculatePercentValue`. */
fn percent_of(value: i32, pct: i32) -> i32 {
    if value <= 0 || pct <= 0 {
        return 0;
    }
    (value as u64 * pct as u32 as u64 / 100) as i32
}

/** @brief Book of Prayer: a share of the heal's power cost back as mana. */
fn priest_book_of_prayer(ctx: &ProcContext, h: &ProcHolder, aura: &ProcAura, out: &mut Vec<ProcAction>) -> ProcResult {
    let Some(p) = ctx.proc_spell else { return ProcResult::Failed };
    let mana = percent_of(ctx.world.power_cost(p) as i32, aura.amount);
    if mana <= 0 {
        return ProcResult::Failed;
    }
    let mut bp = [0; MAX_EFFECT_INDEX];
    bp[0] = mana;
    out.push(ProcAction::CastCustom { caster: ProcUnit::Owner, target: ProcUnit::Owner, spell: BOOK_OF_PRAYER_MANA, bp, by_spell: h.spell.id, cast_item: 0 });
    ProcResult::Ok
}

/** @brief Vampiric Embrace (on the enemy): the priest who cast it heals for a share of the damage it dealt,
 * and with Improved Vampiric Embrace gains mana too. */
fn priest_vampiric_embrace(ctx: &ProcContext, h: &ProcHolder, aura: &ProcAura, out: &mut Vec<ProcAction>) -> ProcResult {
    const HEAL: u32 = 15290;
    const TOUCH_R1: u32 = 45557;
    const TOUCH_R2: u32 = 45558;
    const TOUCH_MANA: u32 = 45966;
    if !ctx.victim_exists || !ctx.victim_alive || h.caster != ctx.world.victim_guid() {
        return ProcResult::Failed;
    }
    let mut bp = [0; MAX_EFFECT_INDEX];
    bp[0] = (aura.amount as u32).wrapping_mul(ctx.amount) as i32 / 100;
    out.push(ProcAction::CastCustom { caster: ProcUnit::Victim, target: ProcUnit::Victim, spell: HEAL, bp, by_spell: h.spell.id, cast_item: 0 });
    let r1 = ctx.spells.get(TOUCH_R1);
    let r2 = ctx.spells.get(TOUCH_R2);
    let die = r1.map_or(0, |s| s.effect_die_sides[1]);
    let mut improved = match r2 {
        Some(s) if ctx.world.has_aura(ProcUnit::Victim, TOUCH_R2) => s.effect_base_points[1] + die,
        _ => 0,
    };
    if improved == 0
        && let Some(s) = r1
        && ctx.world.has_aura(ProcUnit::Victim, TOUCH_R1)
    {
        improved = s.effect_base_points[1] + die;
    }
    if improved != 0 && ctx.amount != 0 {
        let mana = (improved as u32).wrapping_mul(ctx.amount) as i32 / 100;
        if mana != 0 {
            bp[0] = mana;
            out.push(ProcAction::CastCustom { caster: ProcUnit::Victim, target: ProcUnit::Victim, spell: TOUCH_MANA, bp, by_spell: h.spell.id, cast_item: 0 });
        }
    }
    ProcResult::Ok
}

/** @brief Shadowguard: each rank's damage spell hits the attacker. */
fn priest_shadowguard(ctx: &ProcContext, h: &ProcHolder, out: &mut Vec<ProcAction>) -> ProcResult {
    if !ctx.victim_exists {
        return ProcResult::Failed;
    }
    let spell = match h.spell.id {
        18137 => 28377,
        19308 => 28378,
        19309 => 28379,
        19310 => 28380,
        19311 => 28381,
        19312 => 28382,
        _ => return ProcResult::Failed,
    };
    out.push(ProcAction::Cast { caster: ProcUnit::Owner, target: ProcUnit::Victim, spell, by_spell: h.spell.id, cast_item: 0 });
    ProcResult::Ok
}

/** @brief Blessed Recovery: a third of the damage share heals at once per rank's heal spell (it ticks). */
fn priest_blessed_recovery(ctx: &ProcContext, h: &ProcHolder, aura: &ProcAura, out: &mut Vec<ProcAction>) -> ProcResult {
    let spell = match h.spell.id {
        27811 => 27813,
        27815 => 27817,
        _ => 27818,
    };
    let mut bp = [0; MAX_EFFECT_INDEX];
    bp[0] = (ctx.amount.wrapping_mul(aura.amount as u32) / 100 / 3) as i32;
    out.push(ProcAction::CastCustom { caster: ProcUnit::Owner, target: ProcUnit::Owner, spell, bp, by_spell: h.spell.id, cast_item: 0 });
    ProcResult::Ok
}

/** @brief Blood Drinker: while enraged (Death Wish, Recklessness, Enrage), heal for (amount + 1) / 100 % of the
 * maximum health. */
fn warrior_blood_drinker(ctx: &ProcContext, h: &ProcHolder, aura: &ProcAura, out: &mut Vec<ProcAction>) -> ProcResult {
    const ENRAGED: [u32; 7] = [12328, 1719, 12880, 14201, 14202, 14203, 14204];
    if !ENRAGED.iter().any(|&s| ctx.world.has_aura(ProcUnit::Owner, s)) {
        return ProcResult::Failed;
    }
    let heal = (ctx.owner_max_health as i32).wrapping_mul(aura.amount.wrapping_add(1)) / 10000;
    let mut bp = [0; MAX_EFFECT_INDEX];
    bp[0] = heal.max(1);
    out.push(ProcAction::CastCustom { caster: ProcUnit::Owner, target: ProcUnit::Owner, spell: 51619, bp, by_spell: h.spell.id, cast_item: 0 });
    ProcResult::Ok
}

/** @brief Sweeping Strikes (and Adrift Strikes): direct damage hits a second enemy near the owner for the
 * armor-adjusted damage; an Execute on a victim below 20 % on a target above it becomes an extra attack. */
fn warrior_sweeping_strikes(ctx: &ProcContext, h: &ProcHolder, rng: &mut MtRand, out: &mut Vec<ProcAction>) -> ProcResult {
    const TRIGGER: u32 = 12723;
    const EXTRA_ATTACK: u32 = 26654;
    const WHIRLWIND: u32 = 1680;
    const EXECUTE_TRIGGER: u32 = 20647;
    if !ctx.victim_exists || !ctx.victim_alive {
        return ProcResult::Failed;
    }
    if ctx.proc_spell.is_some_and(|p| p.id == EXTRA_ATTACK || p.id == TRIGGER) {
        return ProcResult::Failed;
    }
    if ctx.proc_spell.is_some_and(|p: &SpellEntry| p.internal & SPELL_INTERNAL_DIRECT_DAMAGE == 0) {
        return ProcResult::Failed;
    }
    if ctx.amount == 0 {
        return ProcResult::Failed;
    }
    let radius = if ctx.proc_spell.is_some_and(|p| p.id == WHIRLWIND) { 8.0 } else { ATTACK_DISTANCE };
    let Some(target) = ctx.world.random_enemy_near_owner(radius, rng) else { return ProcResult::Ok };
    let w = ctx.world;
    let scaled = || {
        let initial = (ctx.amount as i32).wrapping_mul(100) / w.armor_reduced_100(None).max(1) as i32;
        initial.wrapping_mul(w.armor_reduced_100(Some(target)) as i32) / 100
    };
    let mut spell = TRIGGER;
    let mut basepoints = 0;
    if ctx.proc_spell.is_some_and(|p| p.id == EXECUTE_TRIGGER) && w.victim_health_pct() <= 20.0 && w.health_pct(target) > 20.0 {
        spell = EXTRA_ATTACK;
    } else {
        basepoints = scaled();
    }
    let unit = ProcUnit::Unit(target);
    if basepoints != 0 {
        let mut bp = [0; MAX_EFFECT_INDEX];
        bp[0] = basepoints;
        out.push(ProcAction::CastCustom { caster: ProcUnit::Owner, target: unit, spell, bp, by_spell: h.spell.id, cast_item: 0 });
    } else {
        out.push(ProcAction::Cast { caster: ProcUnit::Owner, target: unit, spell, by_spell: h.spell.id, cast_item: 0 });
    }
    ProcResult::Ok
}

/** @brief Retaliation: strike back at an attacker in front, unless stunned or otherwise unable to react. */
fn warrior_retaliation(ctx: &ProcContext, h: &ProcHolder, out: &mut Vec<ProcAction>) -> ProcResult {
    if !ctx.victim_exists || !ctx.world.owner_faces_victim() || !ctx.world.owner_can_react() {
        return ProcResult::Failed;
    }
    out.push(ProcAction::Cast { caster: ProcUnit::Owner, target: ProcUnit::Victim, spell: 22858, by_spell: h.spell.id, cast_item: 0 });
    ProcResult::Ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proc_handler::ProcHolder;
    use crate::spell::SpellStore;
    use crate::spell_rules::SpellRules;

    /** @brief A scripted world: auras, facing, one enemy and armor answers. */
    #[derive(Default)]
    struct Fake {
        auras: Vec<u32>,
        behind: bool,
        stunned: bool,
        enemy: Option<u64>,
        victim_pct: f32,
        enemy_pct: f32,
        armor: (u32, u32),
    }

    impl ProcWorld for Fake {
        fn has_aura(&self, _: ProcUnit, spell: u32) -> bool {
            self.auras.contains(&spell)
        }
        fn victim_guid(&self) -> u64 {
            9
        }
        fn power_cost(&self, _: &SpellEntry) -> u32 {
            200
        }
        fn owner_agility(&self) -> f32 {
            80.0
        }
        fn owner_faces_victim(&self) -> bool {
            !self.behind
        }
        fn owner_can_react(&self) -> bool {
            !self.stunned
        }
        fn victim_health_pct(&self) -> f32 {
            self.victim_pct
        }
        fn random_enemy_near_owner(&self, _: f32, _: &mut MtRand) -> Option<u64> {
            self.enemy
        }
        fn health_pct(&self, _: u64) -> f32 {
            self.enemy_pct
        }
        fn armor_reduced_100(&self, guid: Option<u64>) -> u32 {
            if guid.is_some() { self.armor.1 } else { self.armor.0 }
        }
    }

    /** @brief Runs the script of `script` with one aura of `amount` on a melee hit of `amount_dealt`. */
    fn run(script: &str, world: &Fake, proc_spell: Option<&SpellEntry>, dealt: u32, aura_amount: i32) -> (Option<ProcResult>, Vec<ProcAction>) {
        let store = SpellStore::default();
        let rules = SpellRules::default();
        let no_cd = |_: u32| false;
        let spell = SpellEntry { id: 1, script_name: script.to_owned(), ..Default::default() };
        let aura = ProcAura { aura_type: 42, amount: aura_amount, misc: 0 };
        let h = ProcHolder { spell: &spell, caster: 0, cast_item: 0, charges: 0, auras: [Some(aura), None, None], event: None };
        let ctx = ProcContext {
            spells: &store,
            rules: &rules,
            proc_spell,
            proc_cast_time: 0,
            proc_flag: 0,
            proc_extra: 1,
            amount: dealt,
            original_amount: dealt as i32,
            owner_is_player: true,
            owner_is_creature: false,
            owner_alive: true,
            owner_level: 60,
            owner_uses_rage: true,
            owner_max_health: 5000,
            owner_has_mage_armor: false,
            owner_casting: false,
            victim_exists: true,
            victim_alive: true,
            victim_is_owner: false,
            target_healthless_20: false,
            has_cooldown: &no_cd,
            world,
        };
        let mut out = Vec::new();
        let r = on_proc(&ctx, &h, 0, &aura, &mut MtRand::from_seed(1), &mut out);
        (r, out)
    }

    #[test]
    /** @brief Blood Drinker heals (amount + 1) / 100 % of 5000 only while enraged. */
    fn blood_drinker_needs_enrage() {
        let calm = Fake::default();
        assert_eq!(run("spell_warrior_blood_drinker", &calm, None, 100, 99).0, Some(ProcResult::Failed));
        let angry = Fake { auras: vec![12880], ..Default::default() };
        let (r, out) = run("spell_warrior_blood_drinker", &angry, None, 100, 99);
        assert_eq!(r, Some(ProcResult::Ok));
        assert_eq!(out, vec![ProcAction::CastCustom { caster: ProcUnit::Owner, target: ProcUnit::Owner, spell: 51619, bp: [50, 0, 0], by_spell: 1, cast_item: 0 }]);
    }

    #[test]
    /** @brief Sweeping Strikes carries the damage over by both armor reductions. */
    fn sweeping_strikes_scales_by_armor() {
        let w = Fake { enemy: Some(77), armor: (50, 80), victim_pct: 100.0, enemy_pct: 100.0, ..Default::default() };
        let (r, out) = run("spell_warrior_sweeping_strikes", &w, None, 300, 0);
        assert_eq!(r, Some(ProcResult::Ok));
        assert_eq!(out, vec![ProcAction::CastCustom { caster: ProcUnit::Owner, target: ProcUnit::Unit(77), spell: 12723, bp: [480, 0, 0], by_spell: 1, cast_item: 0 }]);
        let alone = Fake::default();
        assert_eq!(run("spell_warrior_sweeping_strikes", &alone, None, 300, 0), (Some(ProcResult::Ok), vec![]));
        assert_eq!(run("spell_warrior_sweeping_strikes", &w, None, 0, 0).0, Some(ProcResult::Failed));
    }

    #[test]
    /** @brief Inspiration checks for crit heals of the four priest heal lines only. */
    fn inspiration_needs_heal_crit() {
        use crate::defines::proc_ex::PROC_EX_CRITICAL_HIT;
        use crate::defines::proc_flag::PROC_FLAG_DEAL_HELPFUL_SPELL;
        let maps = crate::spell_maps::SpellMaps::default();
        let aura = SpellEntry { id: 14892, script_name: "spell_priest_inspiration".to_owned(), ..Default::default() };
        let heal = SpellEntry { id: 2054, spell_family_name: SPELLFAMILY_PRIEST, spell_family_flags: 1 << 10, ..Default::default() };
        let smite = SpellEntry { id: 585, spell_family_name: SPELLFAMILY_PRIEST, spell_family_flags: 1 << 7, ..Default::default() };
        let q = |p: &SpellEntry, ex: u32| {
            let q = crate::proc_event::ProcQuery {
                aura_spell: &aura,
                aura_on_caster: true,
                proc_spell: None,
                proc_flag: PROC_FLAG_DEAL_HELPFUL_SPELL,
                proc_extra: ex,
                is_victim: false,
                triggered_by_aura_or_item: false,
            };
            on_check_proc(&aura, &crate::proc_event::ProcQuery { proc_spell: Some(p), ..q }, 0, &maps).map(|r| r.0)
        };
        assert_eq!(q(&heal, PROC_EX_CRITICAL_HIT), Some(TriggerCheck::Ok));
        assert_eq!(q(&heal, 0), Some(TriggerCheck::Failed));
        assert_eq!(q(&smite, PROC_EX_CRITICAL_HIT), Some(TriggerCheck::Failed));
    }

    #[test]
    /** @brief Book of Prayer skips a repeat of the last heal and returns 10 % of 200 mana. */
    fn book_of_prayer_alternates() {
        use crate::defines::proc_flag::PROC_FLAG_DEAL_HELPFUL_SPELL;
        let maps = crate::spell_maps::SpellMaps::default();
        let aura = SpellEntry { id: 52943, script_name: "spell_priest_book_of_prayer".to_owned(), ..Default::default() };
        let heal = SpellEntry { id: 2054, ..Default::default() };
        let q = crate::proc_event::ProcQuery {
            aura_spell: &aura,
            aura_on_caster: true,
            proc_spell: Some(&heal),
            proc_flag: PROC_FLAG_DEAL_HELPFUL_SPELL,
            proc_extra: 0,
            is_victim: false,
            triggered_by_aura_or_item: false,
        };
        assert_eq!(on_check_proc(&aura, &q, 0, &maps), Some((TriggerCheck::Ok, Some(2054))));
        assert_eq!(on_check_proc(&aura, &q, 2054, &maps), Some((TriggerCheck::Failed, None)));
        let (r, out) = run("spell_priest_book_of_prayer", &Fake::default(), Some(&heal), 0, 10);
        assert_eq!(r, Some(ProcResult::Ok));
        assert_eq!(out, vec![ProcAction::CastCustom { caster: ProcUnit::Owner, target: ProcUnit::Owner, spell: 52942, bp: [20, 0, 0], by_spell: 1, cast_item: 0 }]);
    }

    #[test]
    /** @brief Vampiric Embrace heals its caster (the victim of the proc) only. */
    fn vampiric_embrace_heals_caster() {
        let (r, _) = run("spell_priest_vampiric_embrace", &Fake::default(), None, 200, 20);
        assert_eq!(r, Some(ProcResult::Failed));
    }

    #[test]
    /** @brief Retaliation needs the attacker in front and the owner able to react. */
    fn retaliation_in_front_only() {
        assert_eq!(run("spell_warrior_retaliation", &Fake::default(), None, 10, 0).0, Some(ProcResult::Ok));
        assert_eq!(run("spell_warrior_retaliation", &Fake { behind: true, ..Default::default() }, None, 10, 0).0, Some(ProcResult::Failed));
        assert_eq!(run("spell_warrior_retaliation", &Fake { stunned: true, ..Default::default() }, None, 10, 0).0, Some(ProcResult::Failed));
    }
}
