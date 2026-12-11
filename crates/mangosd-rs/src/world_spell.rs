/*!
 * @brief Spell effects on creature targets (spell pipeline slice S4, first part): at the cast the target's
 * crit and hit rolls (`AddUnitTarget`), then, at once or after the travel time of the missile
 * (`speed`), `DoAllEffectOnTarget`: school damage of every SCHOOL_DAMAGE effect (`CalculateSpellDamage`
 * dice), bonuses and crit (`CalculateSpellDamage(SpellNonMeleeDamage*)`), partial resist, the damage log,
 * `DealDamage` with aggro and kill. A miss or resist only aggroes.
 * Not yet: heals, weapon damage, auras on other units, triggered spells, procs, threat amounts.
 */

use tw_game::aura::AuraData;
use tw_game::defines::aura::SPELL_AURA_PERIODIC_DAMAGE;
use tw_game::defines::effect::{SPELL_EFFECT_APPLY_AURA, SPELL_EFFECT_HEAL, SPELL_EFFECT_SCHOOL_DAMAGE};
use tw_game::melee::{self, Combatant};
use tw_game::spell_damage::{self as sd, CasterExtra, SpellTiming};
use tw_proto::update_fields::unit::*;

use super::combat::f32_field;
use super::*;

/** @brief A creature's stat fields before other units' auras changed them. */
#[derive(Clone, Debug)]
pub struct CreatureBase {
    resistances: [u32; 7],
    damage: [f32; 4],
    attack_time: [f32; 2],
}

/** @brief A spell on its way to a creature (`TargetInfo` with its `timeDelay`). */
#[derive(Clone, Debug)]
pub struct PendingHit {
    pub due_ms: u64,
    pub account: u32,
    pub spell: u32,
    pub target: u64,
    pub crit: bool,
    pub miss: u8,
    /** @brief Custom base points per effect (`CastCustomSpell`); None is the spell's own. */
    pub bp: [Option<i32>; 3],
    /** @brief `HandleProcTriggerDamageAuraProc`: this effect of the (aura) spell is the school damage. */
    pub trigger_eff: Option<usize>,
    /** @brief Cast by a proc (triggered by an aura): procs only with `NOT_A_PROC` and the family exceptions. */
    pub from_proc: bool,
}

/** @brief The effect applies an aura to the unit target (not to the caster). */
fn target_aura_effect(s: &tw_game::spell::SpellEntry, i: usize) -> bool {
    s.effect[i] == SPELL_EFFECT_APPLY_AURA && s.effect_apply_aura_name[i] != 0 && s.effect_implicit_target_a[i] != 1
}

/** @brief The spell deals direct school damage, interrupts, or puts a harmful aura on its unit target. */
pub(super) fn deals_school_damage(s: &tw_game::spell::SpellEntry, store: &tw_game::spell::SpellStore) -> bool {
    s.effect.contains(&SPELL_EFFECT_SCHOOL_DAMAGE)
        || s.effect.contains(&tw_game::defines::effect::SPELL_EFFECT_INTERRUPT_CAST)
        || s.effect.iter().any(|&e| is_weapon_effect(e))
        || ((0..3).any(|i| target_aura_effect(s, i)) && !s.is_positive_spell(store))
}

/** @brief The weapon damage effects (`EffectWeaponDmg`). */
fn is_weapon_effect(e: u32) -> bool {
    use tw_game::defines::effect::*;
    matches!(
        e,
        SPELL_EFFECT_WEAPON_DAMAGE | SPELL_EFFECT_WEAPON_DAMAGE_NOSCHOOL | SPELL_EFFECT_NORMALIZED_WEAPON_DMG | SPELL_EFFECT_WEAPON_PERCENT_DAMAGE
    )
}

/** @brief Radius of an area spell around the caster (`TARGET_LOCATION_CASTER_SRC` + enemies at the source),
 * the largest of its effects; None for other spells. */
pub(super) fn area_radius(s: &tw_game::spell::SpellEntry, cast: &tw_game::cast::CastData) -> Option<f32> {
    use tw_game::defines::target::{TARGET_ENUM_UNITS_ENEMY_AOE_AT_SRC_LOC, TARGET_LOCATION_CASTER_SRC};
    (0..3)
        .filter(|&i| {
            s.effect[i] != 0
                && s.effect_implicit_target_b[i] == TARGET_ENUM_UNITS_ENEMY_AOE_AT_SRC_LOC
                && matches!(s.effect_implicit_target_a[i], TARGET_LOCATION_CASTER_SRC | 0)
        })
        .map(|i| cast.radii.get(&s.effect_radius_index[i]).copied().unwrap_or(0.0))
        .reduce(f32::max)
}

/** @brief Aura update fields of a creature from its aura state. */
pub(super) fn creature_aura_fields(f: &mut tw_kernel::fields::Fields, ua: &tw_game::aura::UnitAuras) {
    for (i, &v) in ua.field_aura.iter().enumerate() {
        f.set(UNIT_FIELD_AURA + i as u16, v);
    }
    for (i, &v) in ua.field_flags.iter().enumerate() {
        f.set(UNIT_FIELD_AURAFLAGS + i as u16, v);
    }
    for (i, &v) in ua.field_levels.iter().enumerate() {
        f.set(UNIT_FIELD_AURALEVELS + i as u16, v);
    }
    for (i, &v) in ua.field_applications.iter().enumerate() {
        f.set(UNIT_FIELD_AURAAPPLICATIONS + i as u16, v);
    }
}

impl World {
    /** @brief `GetCastTime(nullptr)` (no caster: rank 0, no spell mods, no haste) and `GetDuration()` of a
     * spell: the inputs of its bonus coefficient. */
    pub(super) fn spell_timing(game: &tw_game::data::GameData, s: &tw_game::spell::SpellEntry) -> SpellTiming {
        let inputs = tw_game::cast::CastTimeInputs {
            spell_rank: 0,
            cast_speed: 1.0,
            ranged_speed_pct: 1.0,
            ranged_spell: false,
            auto_repeat: false,
        };
        SpellTiming { cast: tw_game::cast::cast_time(&game.cast, s, &inputs, &mut |_, _| {}), duration: game.rules.duration(s) }
    }

    /** @brief `AddUnitTarget` for a creature: crit roll (if the spell can crit), then the hit roll. */
    pub(super) fn roll_spell_target(&mut self, account: u32, s: &tw_game::spell::SpellEntry, target: u64) -> Option<(bool, u8)> {
        let index = self.creatures.index_of(target)?;
        let p = self.sessions.get(&account)?.player.as_ref()?;
        let a = Self::player_combatant(&self.game, p);
        let v = self.creature_combatant(index, a.level)?;
        let class = p.class;
        let game = &self.game;
        let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        let auras = &p.auras;
        let spell_mod = |op: u32, v: &mut f32| auras.apply_spell_mod_f32(&ad, s, op, v);
        let x = CasterExtra { class, spell_mod: &spell_mod };
        let positive = s.is_positive_spell(&game.spells);
        let crit = sd::can_crit(s) && sd::is_spell_crit(&a, Some(&x), &v, s, positive, &mut self.rng);
        let ms = self.world_ms();
        let victim_pos = self.creatures.unit_mut(index).map(|c| c.position(ms))?;
        let p = self.sessions.get(&account)?.player.as_ref()?;
        let from_behind = super::combat::behind(victim_pos, [p.movement.pos[0], p.movement.pos[1], p.movement.pos[2]]);
        let miss = sd::spell_hit_result(&a, Some(&x), &v, s, false, from_behind, &mut self.rng);
        Some((crit, miss))
    }

    /** @brief Living creatures within `radius` of the player that are not friendly and attackable (area spells). */
    pub(super) fn enemies_around(&mut self, account: u32, radius: f32) -> Vec<u64> {
        let Some(p) = self.sessions.get(&account).and_then(|s| s.player.as_ref()) else { return Vec::new() };
        let me = [p.movement.pos[0], p.movement.pos[1], p.movement.pos[2]];
        let my_faction = p.fields.get(UNIT_FIELD_FACTIONTEMPLATE);
        let visible: Vec<u64> = p.visible.iter().copied().collect();
        let ms = self.world_ms();
        let mut out = Vec::new();
        for g in visible {
            let Some(i) = self.creatures.index_of(g) else { continue };
            let Some(c) = self.creatures.unit_mut(i) else { continue };
            if c.died_at.is_some() {
                continue;
            }
            let q = c.position(ms);
            let reach = f32_field(&c.fields, UNIT_FIELD_BOUNDINGRADIUS);
            let d = ((q[0] - me[0]).powi(2) + (q[1] - me[1]).powi(2) + (q[2] - me[2]).powi(2)).sqrt();
            let faction = c.fields.get(UNIT_FIELD_FACTIONTEMPLATE);
            // SPELL_TARGETS_AOE_DAMAGE: anything not friendly, neutral creatures included.
            // IsValidAttackTarget, the flag part: non-attackable, immune to players, not selectable.
            let untouchable = c.fields.get(UNIT_FIELD_FLAGS) & (0x2 | 0x100 | 0x0200_0000) != 0;
            if d - reach <= radius && !untouchable && !self.factions_friendly(my_faction, faction) {
                out.push(g);
            }
        }
        out
    }

    /** @brief Queues or applies the hit, by the spell's speed and the distance to the target. */
    pub(super) fn launch_spell_hit(&mut self, account: u32, s: &tw_game::spell::SpellEntry, target: u64, crit: bool, miss: u8) {
        let mut delay = 0u64;
        if s.speed > 0.0 {
            let ms = self.world_ms();
            let from = self.player_mut(account).map(|p| [p.movement.pos[0], p.movement.pos[1], p.movement.pos[2]]);
            let to = self.creatures.index_of(target).and_then(|i| self.creatures.unit_mut(i)).map(|c| c.position(ms));
            if let (Some(a), Some(b)) = (from, to) {
                let d = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt().max(5.0);
                delay = (d / s.speed * 1000.0).floor() as u64;
            }
        }
        let hit = PendingHit { due_ms: u64::from(self.world_ms()) + delay, account, spell: s.id, target, crit, miss, bp: [None; 3], trigger_eff: None, from_proc: false };
        if delay == 0 {
            self.apply_spell_hit(&hit);
        } else {
            self.pending_hits.push(hit);
        }
    }

    /** @brief `EffectHeal` from a player on a player (itself or another one in the world): dice, healing done
     * (caster) and taken (target, with its own spell mods), crit, `DealHeal`, heal log to both sides' viewers. */
    pub(super) fn heal_player(&mut self, account: u32, s: &tw_game::spell::SpellEntry, target_account: u32) {
        self.heal_player_bp(account, s, target_account, [None; 3]);
    }

    /** @brief `heal_player` of a cast with custom base points (`CastCustomSpell`). */
    pub(super) fn heal_player_bp(&mut self, account: u32, s: &tw_game::spell::SpellEntry, target_account: u32, bp: [Option<i32>; 3]) {
        let Some(p) = self.sessions.get(&account).and_then(|x| x.player.as_ref()) else { return };
        let Some(t) = self.sessions.get(&target_account).and_then(|x| x.player.as_ref()) else { return };
        if p.combat.dead || t.combat.dead {
            return;
        }
        let a: Combatant = Self::player_combatant(&self.game, p);
        let v: Combatant = Self::player_combatant(&self.game, t);
        let (guid, target) = (p.guid, t.guid);
        let game = &self.game;
        let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        let (auras, t_auras) = (&p.auras, &t.auras);
        let timing = Self::spell_timing(game, s);
        let spell_mod = |op: u32, val: &mut f32| auras.apply_spell_mod_f32(&ad, s, op, val);
        let t_spell_mod = |op: u32, val: &mut f32| t_auras.apply_spell_mod_f32(&ad, s, op, val);
        let x = CasterExtra { class: p.class, spell_mod: &spell_mod };
        let xv = CasterExtra { class: t.class, spell_mod: &t_spell_mod };
        let rng = &mut self.rng;
        let crit = sd::can_crit(s) && sd::is_spell_crit(&a, Some(&x), &v, s, true, rng);
        let mut heal = 0u32;
        for i in 0..3 {
            if s.effect[i] == SPELL_EFFECT_HEAL {
                let base = auras.effect_value_roll(&ad, s, i, bp[i], &mut |lo, hi| rng.irand(lo, hi));
                let done = sd::heal_done(&a, Some(&x), &v, s, timing, i, base);
                heal += sd::heal_taken(Some(&xv), &v, s, timing, i, done);
            }
        }
        if crit {
            heal = sd::heal_crit_bonus(s, heal);
        }
        let t = self.player_mut(target_account).expect("player");
        let (cur, max) = (t.fields.get(UNIT_FIELD_HEALTH), t.fields.get(UNIT_FIELD_MAXHEALTH));
        t.fields.set(UNIT_FIELD_HEALTH, (cur + heal).min(max));
        let log = Packet::new(op::SMSG_SPELLHEALLOG, sd::heal_log(target, guid, s.id, heal, crit));
        self.send_to_viewers(guid, &log);
        if target != guid {
            self.send_to_viewers_except(guid, &log);
        }
    }

    /** @brief `Aura::HandleSchoolAbsorb` on application: the caster's bonus (10% of +healing for Power Word:
     * Shield, of +spell damage for the wards) is added to the new shield of `spell` from `account` on the
     * player of `target_account`. */
    pub(super) fn add_absorb_bonus(&mut self, account: u32, s: &tw_game::spell::SpellEntry, target_account: u32) {
        let Some(p) = self.sessions.get(&account).and_then(|x| x.player.as_ref()) else { return };
        let caster = p.guid;
        let bonus = sd::absorb_bonus(s, &Self::player_combatant(&self.game, p), &self.game.spells);
        if bonus == 0 {
            return;
        }
        let Some(t) = self.sessions.get_mut(&target_account).and_then(|x| x.player.as_mut()) else { return };
        if let Some(h) = t.auras.holders.iter_mut().rev().find(|h| h.spell == s.id && h.caster == caster) {
            for a in h.auras.iter_mut().flatten() {
                if a.aura_type == tw_game::defines::aura::SPELL_AURA_SCHOOL_ABSORB {
                    a.amount += bonus;
                }
            }
        }
    }

    /** @brief `EffectAddComboPoints`: a positive value adds that many points on the target. */
    fn effect_add_combo_points(&mut self, account: u32, target: u64, gain: i32) {
        if gain > 0 {
            self.add_combo_points(account, target, gain.min(i32::from(i8::MAX)) as u8);
        }
    }

    /** @brief `GetCreatureTypeMask` of a creature (0 without a type). */
    pub(super) fn creature_type_mask(&self, index: usize) -> u32 {
        let t = self.creatures.unit(index).and_then(|c| self.creatures.data().template(c.entry)).map_or(0, |t| t.creature_type);
        if t == 0 { 0 } else { 1 << (t - 1) }
    }

    /** @brief Refreshes a player's own values for aura value hooks (`SelfValues`) from its fields and auras. */
    pub(super) fn refresh_self_values(&mut self, account: u32) {
        let game = &self.game;
        let Some(p) = self.sessions.get_mut(&account).and_then(|x| x.player.as_mut()) else { return };
        let a = Self::player_combatant(game, p);
        let fs = super::combat::Fs(&p.fields);
        p.auras.self_values = tw_game::aura::SelfValues {
            attack_power: tw_game::stats::PlayerStats::total_attack_power(&fs, tw_game::melee::BASE_ATTACK),
            combo_points: u32::from(p.combat.combo_points),
            max_health: p.fields.get(UNIT_FIELD_MAXHEALTH),
            spirit: a.spirit,
            cast_speed_mod: f32::from_bits(p.fields.get(UNIT_MOD_CAST_SPEED)),
            spell_power: [
                tw_game::spell_damage::base_damage_done(&a, &game.spells, 1 << 2),
                tw_game::spell_damage::base_damage_done(&a, &game.spells, 1 << 5),
            ],
            // CREATURE_TYPE_HUMANOID; forms with their own creature type are not modelled.
            creature_type_mask: 1 << 6,
            combo_target: p.combat.combo_target,
        };
    }

    /** @brief `CalculateDuration` of `spell` with the player as the caster. */
    pub(super) fn player_aura_duration(&self, account: u32, spell: u32) -> Option<i32> {
        let game = &self.game;
        let s = game.spells.get(spell)?;
        let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        self.player(account).map(|p| p.auras.calculate_duration(&ad, s))
    }

    /** @brief The player as the caster of an aura on a unit of `target_type_mask`, its values refreshed first. */
    pub(super) fn player_value_caster(&mut self, account: u32, target_type_mask: u32) -> Option<tw_game::scripts::spells::ValueCaster> {
        self.refresh_self_values(account);
        self.player(account).map(|p| p.auras.value_caster(target_type_mask))
    }

    /** @brief `EffectApplyAura` of a friendly spell from a player on another player: amounts from the caster's
     * effect values, one holder through the target's aura engine, stats and fields synced, aura packets to the
     * target. */
    pub(super) fn buff_player(&mut self, account: u32, s: &tw_game::spell::SpellEntry, target_account: u32) {
        let Some(p) = self.sessions.get(&account).and_then(|x| x.player.as_ref()) else { return };
        if self.sessions.get(&target_account).and_then(|x| x.player.as_ref()).is_none_or(|t| t.combat.dead) {
            return;
        }
        let guid = p.guid;
        let cv = self.player_value_caster(account, 1 << 6);
        let cd = self.player_aura_duration(account, s.id);
        let Some(p) = self.sessions.get(&account).and_then(|x| x.player.as_ref()) else { return };
        let game = &self.game;
        let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        let rng = &mut self.rng;
        let amounts: [Option<i32>; 3] = std::array::from_fn(|i| {
            tw_game::spell::is_effect_applies_aura(s.effect[i]).then(|| p.auras.effect_value_roll(&ad, s, i, None, &mut |lo, hi| rng.irand(lo, hi)))
        });
        let Some(t) = self.sessions.get_mut(&target_account).and_then(|x| x.player.as_mut()) else { return };
        if !t.auras.add_from_caster(&ad, s.id, guid, amounts, cv.as_ref(), cd) {
            return;
        }
        let shield = t.auras.holders.iter().any(|h| h.spell == s.id && h.auras.iter().flatten().any(|a| a.aura_type == tw_game::defines::aura::SPELL_AURA_SCHOOL_ABSORB));
        tw_world::login_state::sync_auras(game, &mut t.auras, &mut t.stats, &mut t.fields);
        let packets: Vec<Packet> = t.auras.packets.drain(..).map(|(o, b)| Packet::new(o, b)).collect();
        if let Some(session) = self.sessions.get_mut(&target_account) {
            session.outbox.extend(packets);
        }
        if shield {
            self.add_absorb_bonus(account, s, target_account);
        }
    }

    /** @brief `EffectEnergize` on the caster: dice, `ModifyPower`, SMSG_SPELLENERGIZELOG. */
    pub(super) fn self_energize(&mut self, account: u32, s: &tw_game::spell::SpellEntry) {
        self.self_energize_bp(account, s, [None; 3]);
    }

    /** @brief `self_energize` of a cast with custom base points (`CastCustomSpell`). */
    pub(super) fn self_energize_bp(&mut self, account: u32, s: &tw_game::spell::SpellEntry, bp: [Option<i32>; 3]) {
        use tw_game::defines::effect::SPELL_EFFECT_ENERGIZE;
        let game = &self.game;
        let rng = &mut self.rng;
        let Some(p) = self.sessions.get_mut(&account).and_then(|x| x.player.as_mut()) else { return };
        if p.combat.dead {
            return;
        }
        let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        let guid = p.guid;
        let mut logs = Vec::new();
        for i in 0..3 {
            if s.effect[i] != SPELL_EFFECT_ENERGIZE {
                continue;
            }
            let power = s.effect_misc_value[i];
            if !(0..5).contains(&power) {
                continue;
            }
            let amount = p.auras.effect_value_roll(&ad, s, i, bp[i], &mut |lo, hi| rng.irand(lo, hi)).max(0) as u32;
            let max = p.fields.get(UNIT_FIELD_MAXPOWER1 + power as u16);
            if max == 0 {
                continue;
            }
            let idx = UNIT_FIELD_POWER1 + power as u16;
            p.fields.set(idx, (p.fields.get(idx) + amount).min(max));
            let mut b = Vec::new();
            sd::pack_guid(&mut b, guid);
            sd::pack_guid(&mut b, guid);
            b.extend_from_slice(&s.id.to_le_bytes());
            b.extend_from_slice(&(power as u32).to_le_bytes());
            b.extend_from_slice(&amount.to_le_bytes());
            logs.push(Packet::new(op::SMSG_SPELLENERGIZELOG, b));
        }
        for l in &logs {
            self.send_to_viewers(guid, l);
        }
    }

    /** @brief Execute (`spell_warrior_execute`): effect 0 plus the rage left times the damage multiplier
     * becomes the base points of the trigger 20647, which rolls its own hit and empties the rage bar. */
    pub(super) fn cast_execute(&mut self, account: u32, s: &tw_game::spell::SpellEntry, target: u64) {
        const EXECUTE_TRIGGER: u32 = 20647;
        let Some(ts) = self.game.spells.get(EXECUTE_TRIGGER).cloned() else { return };
        let game = &self.game;
        let rng = &mut self.rng;
        let Some(p) = self.sessions.get_mut(&account).and_then(|x| x.player.as_mut()) else { return };
        let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        let damage = p.auras.effect_value_roll(&ad, s, 0, None, &mut |lo, hi| rng.irand(lo, hi));
        let rage = p.fields.get(UNIT_FIELD_POWER1 + 1) as f32;
        let mut extra = (rage * s.dmg_multiplier[0]) as i32;
        p.auras.apply_spell_mod_i32(&ad, s, tw_game::defines::spellmod::SPELLMOD_EFFECT_PAST_FIRST, &mut extra);
        let bp0 = damage + extra;
        let Some((crit, miss)) = self.roll_spell_target(account, &ts, target) else { return };
        if let Some(p) = self.player_mut(account) {
            p.fields.set(UNIT_FIELD_POWER1 + 1, 0);
        }
        let guid = self.player_mut(account).map_or(0, |p| p.guid);
        let (hits, misses): (Vec<u64>, Vec<(u64, u8)>) = if miss == 0 { (vec![target], vec![]) } else { (vec![], vec![(target, miss)]) };
        let t = tw_game::cast::CastTargets { mask: tw_game::defines::target_flag::TARGET_FLAG_UNIT, unit: target, ..Default::default() };
        let go = Packet::new(op::SMSG_SPELL_GO, tw_game::cast::spell_go(guid, EXECUTE_TRIGGER, 0, &hits, &misses, &t));
        self.send_to_viewers(guid, &go);
        let hit = PendingHit { due_ms: 0, account, spell: EXECUTE_TRIGGER, target, crit, miss, bp: [Some(bp0), None, None], trigger_eff: None, from_proc: false };
        self.apply_spell_hit(&hit);
    }

    /** @brief A triggered aura spell of the player on a creature (no hit roll: triggered spells of charges and
     * the like land), e.g. Charge Stun. */
    pub(super) fn creature_spell_aura(&mut self, account: u32, spell: u32, target: u64) {
        let Some(index) = self.creatures.index_of(target) else { return };
        let cv = self.player_value_caster(account, self.creature_type_mask(index));
        let cd = self.player_aura_duration(account, spell);
        let game = &self.game;
        let Some(p) = self.sessions.get(&account).and_then(|x| x.player.as_ref()) else { return };
        let caster = p.guid;
        let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        let Some(c) = self.creatures.unit_mut(index) else { return };
        if c.died_at.is_some() {
            return;
        }
        let level = c.fields.get(UNIT_FIELD_LEVEL);
        let ua = c.auras.get_or_insert_with(|| tw_game::aura::UnitAuras::new(target, level, false));
        ua.add_from_caster(&ad, spell, caster, [None; 3], cv.as_ref(), cd);
        ua.events.clear();
        ua.packets.clear();
        let ua = c.auras.take().expect("auras");
        creature_aura_fields(&mut c.fields, &ua);
        c.auras = Some(ua);
        self.pending_values.insert(index);
        self.recalc_creature_stats(index);
    }

    /** @brief Per tick: hits whose missiles arrived. */
    pub(super) fn update_spell_hits(&mut self) {
        let now = u64::from(self.world_ms());
        let (due, wait): (Vec<PendingHit>, Vec<PendingHit>) = std::mem::take(&mut self.pending_hits).into_iter().partition(|h| h.due_ms <= now);
        self.pending_hits = wait;
        for h in due {
            self.apply_spell_hit(&h);
        }
    }

    /** @brief `DoAllEffectOnTarget` on a creature for the damage effects. */
    pub(super) fn apply_spell_hit(&mut self, h: &PendingHit) {
        let now = unix_now();
        let Some(s) = self.game.spells.get(h.spell).cloned() else { return };
        let Some(index) = self.creatures.index_of(h.target) else { return };
        if self.creatures.unit(index).is_none_or(|c| c.died_at.is_some()) {
            return;
        }
        let cv = self.player_value_caster(h.account, self.creature_type_mask(index));
        let cd = self.player_aura_duration(h.account, h.spell);
        let Some(p) = self.sessions.get(&h.account).and_then(|x| x.player.as_ref()) else { return };
        if p.combat.dead {
            return;
        }
        let caster = p.guid;
        // Evade: nothing happens; other misses still put the creature in combat.
        if h.miss == sd::SPELL_MISS_EVADE {
            return;
        }
        if h.miss != sd::SPELL_MISS_NONE {
            if h.trigger_eff.is_none() {
                let ex = tw_game::proc_event::spell_proc_ex(h.miss, Some(Default::default()));
                self.spell_hit_procs(h.account, index, &s, h.from_proc, ex, 0, 0, false);
            }
            self.spell_aggro(index, caster, now);
            return;
        }
        if h.trigger_eff.is_none() && s.effect.contains(&tw_game::defines::effect::SPELL_EFFECT_INTERRUPT_CAST) {
            self.effect_interrupt_cast(index, &s);
        }
        let Some(p) = self.sessions.get(&h.account).and_then(|x| x.player.as_ref()) else { return };
        let a: Combatant = Self::player_combatant(&self.game, p);
        let Some(v) = self.creature_combatant(index, a.level) else { return };
        let class = p.class;
        let game = &self.game;
        let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        let auras = &p.auras;
        let timing = Self::spell_timing(game, &s);
        let spell_mod = |op: u32, val: &mut f32| auras.apply_spell_mod_f32(&ad, &s, op, val);
        let x = CasterExtra { class, spell_mod: &spell_mod };
        // HandleEffects in index order: SCHOOL_DAMAGE adds its dice roll to the damage, APPLY_AURA rolls the
        // aura amount (periodic damage with the caster's DOT bonus, HandlePeriodicDamage).
        let rng = &mut self.rng;
        let mut damage = 0i32;
        let mut first_eff = None;
        let mut amounts: [Option<i32>; 3] = [None; 3];
        let mut combo_gain = 0i32;
        for i in 0..3 {
            if s.effect[i] == SPELL_EFFECT_SCHOOL_DAMAGE || h.trigger_eff == Some(i) {
                first_eff.get_or_insert(i);
                damage += auras.effect_value_roll_on(&ad, &s, i, h.bp[i], h.target, &mut |lo, hi| rng.irand(lo, hi));
            } else if h.trigger_eff.is_none() && s.effect[i] == tw_game::defines::effect::SPELL_EFFECT_ADD_COMBO_POINTS {
                combo_gain += auras.effect_value_roll_on(&ad, &s, i, h.bp[i], h.target, &mut |lo, hi| rng.irand(lo, hi));
            } else if h.trigger_eff.is_none() && target_aura_effect(&s, i) {
                let mut v_amount = auras.effect_value_roll_on(&ad, &s, i, h.bp[i], h.target, &mut |lo, hi| rng.irand(lo, hi));
                if s.effect_apply_aura_name[i] == SPELL_AURA_PERIODIC_DAMAGE && s.dmg_class <= sd::SPELL_DAMAGE_CLASS_MAGIC {
                    v_amount = sd::bonus_done(&a, Some(&x), &v, &s, &game.spells, timing, i, v_amount.max(0) as u32, 1.0, true) as i32;
                }
                amounts[i] = Some(v_amount);
            }
        }
        // EffectWeaponDmg (at the last weapon effect): effect bonuses, weapon percent, then the weapon roll.
        if h.trigger_eff.is_none() && s.effect.iter().any(|&e| is_weapon_effect(e)) {
            use tw_game::defines::effect::*;
            let (mut bonus, mut pct, mut normalized) = (0i32, 1.0f32, false);
            for j in 0..3 {
                match s.effect[j] {
                    SPELL_EFFECT_WEAPON_DAMAGE | SPELL_EFFECT_WEAPON_DAMAGE_NOSCHOOL => {
                        bonus += auras.effect_value_roll(&ad, &s, j, None, &mut |lo, hi| rng.irand(lo, hi));
                    }
                    SPELL_EFFECT_NORMALIZED_WEAPON_DMG => {
                        bonus += auras.effect_value_roll(&ad, &s, j, None, &mut |lo, hi| rng.irand(lo, hi));
                        normalized = true;
                    }
                    SPELL_EFFECT_WEAPON_PERCENT_DAMAGE => {
                        pct *= auras.effect_value_roll(&ad, &s, j, None, &mut |lo, hi| rng.irand(lo, hi)) as f32 / 100.0;
                        bonus = (bonus as f32 * pct) as i32;
                    }
                    _ => {}
                }
            }
            let att = if s.dmg_class == sd::SPELL_DAMAGE_CLASS_RANGED { melee::RANGED_ATTACK } else { melee::BASE_ATTACK };
            if bonus != 0 {
                bonus = (bonus as f32 * a.damage_total_pct[att]) as i32;
            }
            if v.immune_school_mask & 1 == 0 {
                let (mut lo, mut hi) = if normalized {
                    p.stats.min_max_damage(&super::combat::Fs(&p.fields), att, true)
                } else {
                    a.damage[att]
                };
                lo = lo.max(0.0);
                hi = hi.max(0.0);
                if lo > hi {
                    std::mem::swap(&mut lo, &mut hi);
                }
                if hi == 0.0 {
                    hi = 5.0;
                }
                bonus += (rng.urand(lo as u32, hi as u32) as f32 * pct) as i32;
            }
            first_eff.get_or_insert(s.effect.iter().position(|&e| is_weapon_effect(e)).unwrap_or(0));
            damage += bonus.max(0);
        }
        let mut stats_changed = false;
        // AddSpellAuraHolder on the creature (DoSpellHitOnUnit), before the damage.
        if amounts.iter().any(Option::is_some)
            && let Some(c) = self.creatures.unit_mut(index)
        {
            let level = c.fields.get(UNIT_FIELD_LEVEL);
            let ua = c.auras.get_or_insert_with(|| tw_game::aura::UnitAuras::new(h.target, level, false));
            ua.add_from_caster(&ad, s.id, caster, amounts, cv.as_ref(), cd);
            ua.events.clear();
            ua.packets.clear();
            let ua = c.auras.take().expect("auras");
            creature_aura_fields(&mut c.fields, &ua);
            c.auras = Some(ua);
            self.pending_values.insert(index);
            stats_changed = true;
        }
        let Some(first_eff) = first_eff else {
            self.effect_add_combo_points(h.account, h.target, combo_gain);
            self.recalc_creature_stats(index);
            // Auras that deal or heal over time proc at once (amount 1), others with amount 0.
            use tw_game::defines::aura::*;
            let dot = s.effect_apply_aura_name.iter().any(|&t| {
                matches!(
                    t,
                    SPELL_AURA_PERIODIC_DAMAGE
                        | SPELL_AURA_PERIODIC_DAMAGE_PERCENT
                        | SPELL_AURA_PERIODIC_LEECH
                        | SPELL_AURA_PERIODIC_HEALTH_FUNNEL
                        | SPELL_AURA_PERIODIC_HEAL
                        | SPELL_AURA_OBS_MOD_HEALTH
                        | SPELL_AURA_POWER_BURN_MANA
                        | SPELL_AURA_SCHOOL_ABSORB
                )
            });
            let arcane_projectile = s.spell_family_name == tw_game::defines::family::SPELLFAMILY_MAGE && s.spell_family_flags == 0x40800;
            let amount = u32::from(dot || arcane_projectile);
            let ex = tw_game::proc_event::spell_proc_ex(sd::SPELL_MISS_NONE, Some(Default::default()));
            self.spell_hit_procs(h.account, index, &s, h.from_proc, ex, amount, amount as i32, false);
            self.spell_aggro(index, caster, now);
            return;
        };
        let (mut dealt, hit_info) = sd::calculate(&a, Some(&x), &v, None, &s, &game.spells, timing, first_eff, damage, h.crit, 1.0, false);
        let original = dealt;
        // CalculateAbsorbResistBlock: partial resist of non-binary magic.
        let mask = sd::school_mask(&s);
        let mut resist = 0i32;
        if dealt > 0 {
            let can_resist = mask & 1 == 0 && !s.is_binary && s.attributes_ex4 & tw_game::defines::attr_ex4::SPELL_ATTR_EX4_IGNORE_RESISTANCES == 0;
            let chance = melee::spell_resist_chance(&a, &v, mask, true);
            if can_resist || chance < 0.0 {
                resist = (dealt as i64 as f32 * melee::roll_resist_multiplier(chance, rng)) as i32;
            }
            if resist < 0 {
                dealt += resist.unsigned_abs();
            } else {
                dealt = dealt.saturating_sub(resist as u32);
            }
        }
        let log = Packet::new(
            op::SMSG_SPELLNONMELEEDAMAGELOG,
            sd::damage_log(h.target, caster, s.id, dealt, s.school as u8, 0, resist, hit_info),
        );
        self.send_to_viewers(caster, &log);
        self.effect_add_combo_points(h.account, h.target, combo_gain);
        if stats_changed {
            self.recalc_creature_stats(index);
        }
        // Procs before the damage lands; the triggered damage of a proc aura procs nothing.
        if h.trigger_eff.is_none() {
            let d = tw_game::proc_event::SpellDamageEx { resist: resist.max(0) as u32, damage: dealt, crit: hit_info & sd::SPELL_HIT_TYPE_CRIT != 0, ..Default::default() };
            let ex = tw_game::proc_event::spell_proc_ex(sd::SPELL_MISS_NONE, Some(d));
            self.spell_hit_procs(h.account, index, &s, h.from_proc, ex, dealt, original as i32, true);
            if self.creatures.unit(index).is_none_or(|c| c.died_at.is_some()) {
                return;
            }
        }
        // DealDamage.
        let Some(c) = self.creatures.unit_mut(index) else { return };
        let health = c.fields.get(UNIT_FIELD_HEALTH).saturating_sub(dealt);
        c.fields.set(UNIT_FIELD_HEALTH, health);
        self.pending_values.insert(index);
        if health == 0 {
            self.creature_died(index, h.account, now);
        } else {
            self.spell_aggro(index, caster, now);
        }
    }

    /** @brief Per tick: creature aura durations, periodic damage ticks (`Aura::PeriodicTick`), expiry. */
    pub(super) fn update_creature_auras(&mut self) {
        let dt = TICK.as_millis() as i32;
        let now = unix_now();
        for index in self.creatures.active() {
            let Some(c) = self.creatures.unit(index) else { continue };
            if c.auras.is_none() || c.died_at.is_some() {
                continue;
            }
            let side = super::proc::ProcSide::Creature(index);
            let ticks = self.update_side_auras(side, dt);
            self.run_periodic_ticks(side, &ticks, now);
            let game = &self.game;
            let Some(c) = self.creatures.unit_mut(index) else { continue };
            let Some(ua) = c.auras.as_mut() else { continue };
            let expired: Vec<u64> =
                ua.holders.iter().filter(|h| !(h.permanent || h.passive) && h.duration == 0).map(|h| h.serial).collect();
            if !expired.is_empty() {
                let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
                for serial in expired {
                    ua.remove_holder_by(&ad, serial, tw_game::aura::remove_mode::AURA_REMOVE_BY_EXPIRE);
                }
                ua.events.clear();
                ua.packets.clear();
                let ua = c.auras.take().expect("auras");
                creature_aura_fields(&mut c.fields, &ua);
                c.auras = Some(ua);
                self.pending_values.insert(index);
                self.recalc_creature_stats(index);
            }
        }
    }

    /**
     * @brief One periodic damage tick on a creature from a player's aura, in the `Aura::PeriodicTick` order:
     * amount, `OnPeriodicCalculateAmount`, Starshards' growth, `OnPeriodicDamageCalculateAmount`, damage taken,
     * resist, log, deal, `OnPeriodicDamageAfterDeal`.
     */
    pub(super) fn periodic_damage(&mut self, index: usize, t: &tw_game::aura::PeriodicTick, now: i64) {
        let (caster, spell, eff, amount) = (t.caster, t.spell, t.eff, t.amount);
        let Some(s) = self.game.spells.get(spell).cloned() else { return };
        if self.creatures.unit(index).is_none_or(|c| c.died_at.is_some()) {
            return;
        }
        let Some((account, p)) = self.sessions.iter().find_map(|(&k, x)| x.player.as_ref().filter(|p| p.guid == caster).map(|p| (k, p))) else {
            return;
        };
        let a = Self::player_combatant(&self.game, p);
        let Some(v) = self.creature_combatant(index, a.level) else { return };
        let mask = sd::school_mask(&s);
        if v.immune_school_mask & mask != 0 {
            return;
        }
        let side = super::proc::ProcSide::Creature(index);
        let hook = self.tick_hook(side, t);
        let mut pdamage = amount.max(0) as u32;
        if let Some(h) = &hook {
            let mut f = pdamage as f32;
            let view = super::proc::WorldView { w: self, owner: side, other: None };
            tw_game::scripts::spells::on_periodic_calculate_amount(&h.hook(), &view, &mut f);
            pdamage = (f.max(0.0) + self.rng.frand(0.0, 1.0)).floor() as u32;
        }
        if s.fits_family(tw_game::defines::family::SPELLFAMILY_PRIEST, 1u64 << tw_game::defines::class_flag::CF_PRIEST_STARSHARDS) {
            // (-1 + (ticks - 1) / 2) in int, then double.
            let step = -1 + (t.tick as i32 - 1) / 2;
            let d = (f64::from(step) * (f64::from(s.simple_value(0)) / 3.0)).max(0.0);
            pdamage = (pdamage as f32 + d as f32 + self.rng.frand(0.0, 1.0)).floor() as u32;
        }
        if let Some(h) = &hook {
            let mut f = pdamage as f32;
            let view = super::proc::WorldView { w: self, owner: side, other: None };
            tw_game::scripts::spells::on_periodic_damage_calculate_amount(&h.hook(), &view, &self.game.maps, &mut f);
            pdamage = (f.max(0.0) + self.rng.frand(0.0, 1.0)).floor() as u32;
        }
        let timing = Self::spell_timing(&self.game, &s);
        let mut d = sd::bonus_taken(None, &v, &s, timing, eff, pdamage, false, true);
        let mut resist = 0i32;
        if d > 0 {
            let can_resist = mask & 1 == 0 && !s.is_binary && s.attributes_ex4 & tw_game::defines::attr_ex4::SPELL_ATTR_EX4_IGNORE_RESISTANCES == 0;
            let chance = melee::spell_resist_chance(&a, &v, mask, true);
            if can_resist || chance < 0.0 {
                let chance = if chance < 0.0 { chance } else { chance * 0.1 };
                resist = (d as i64 as f32 * melee::roll_resist_multiplier(chance, &mut self.rng)) as i32;
            }
            if resist < 0 {
                d += resist.unsigned_abs();
            } else {
                d = d.saturating_sub(resist as u32);
            }
        }
        let target = tw_world::creature::CreatureData::full_guid(self.creatures.spawn(index));
        let log = Packet::new(
            op::SMSG_PERIODICAURALOG,
            sd::periodic_damage_log(target, caster, spell, SPELL_AURA_PERIODIC_DAMAGE, d, s.school, 0, resist),
        );
        self.send_to_viewers(caster, &log);
        let Some(c) = self.creatures.unit_mut(index) else { return };
        let health = c.fields.get(UNIT_FIELD_HEALTH).saturating_sub(d);
        c.fields.set(UNIT_FIELD_HEALTH, health);
        self.pending_values.insert(index);
        if health == 0 {
            self.creature_died(index, account, now);
        } else {
            self.spell_aggro(index, caster, now);
        }
        if let Some(h) = &hook {
            let mut actions = Vec::new();
            {
                let mut rng = std::mem::replace(&mut self.rng, tw_common::rng::MtRand::from_seed(0));
                let view = super::proc::WorldView { w: self, owner: side, other: None };
                tw_game::scripts::spells::on_periodic_damage_after_deal(&h.hook(), &view, &mut rng, &mut actions);
                self.rng = rng;
            }
            for x in &actions {
                self.apply_proc_action(side, None, x);
            }
        }
    }

    /** @brief Creature stats under the auras other units put on it: armor and resistances (MOD_RESISTANCE,
     * MOD_RESISTANCE_PCT), melee damage from attack power (MOD_ATTACK_POWER over 14 per second of swing,
     * MOD_ATTACK_POWER_PCT is not applied), swing time (MOD_MELEE_HASTE). The unmodified values are kept while
     * such auras exist and restored when the last one goes. */
    pub(super) fn recalc_creature_stats(&mut self, index: usize) {
        use tw_game::defines::aura::*;
        let guid = tw_world::creature::CreatureData::full_guid(self.creatures.spawn(index));
        let Some(c) = self.creatures.unit_mut(index) else { return };
        let mods: Vec<(u32, i32, i32)> = c
            .auras
            .as_ref()
            .map(|ua| {
                ua.holders
                    .iter()
                    .filter(|h| h.caster != guid)
                    .flat_map(|h| h.auras.iter().flatten())
                    .filter(|a| matches!(a.aura_type, SPELL_AURA_MOD_RESISTANCE | SPELL_AURA_MOD_RESISTANCE_PCT | SPELL_AURA_MOD_ATTACK_POWER | SPELL_AURA_MOD_MELEE_HASTE))
                    .map(|a| (a.aura_type, a.amount, a.misc))
                    .collect()
            })
            .unwrap_or_default();
        let f = &mut c.fields;
        let base = self.creature_base.entry(index).or_insert_with(|| CreatureBase {
            resistances: std::array::from_fn(|i| f.get(UNIT_FIELD_RESISTANCES + i as u16)),
            damage: [
                f32_field(f, UNIT_FIELD_MINDAMAGE),
                f32_field(f, UNIT_FIELD_MAXDAMAGE),
                f32_field(f, UNIT_FIELD_MINOFFHANDDAMAGE),
                f32_field(f, UNIT_FIELD_MAXOFFHANDDAMAGE),
            ],
            attack_time: [f32_field(f, UNIT_FIELD_BASEATTACKTIME), f32_field(f, UNIT_FIELD_BASEATTACKTIME + 1)],
        });
        for school in 0..7u16 {
            let bit = 1i32 << school;
            let flat: i32 = mods.iter().filter(|m| m.0 == SPELL_AURA_MOD_RESISTANCE && m.2 & bit != 0).map(|m| m.1).sum();
            let pct = mods
                .iter()
                .filter(|m| m.0 == SPELL_AURA_MOD_RESISTANCE_PCT && m.2 & bit != 0)
                .fold(1.0f32, |acc, m| acc * (100.0 + m.1 as f32) / 100.0);
            let v = ((base.resistances[school as usize] as i32 + flat) as f32 * pct) as i32;
            f.set(UNIT_FIELD_RESISTANCES + school, v.max(0) as u32);
        }
        let haste = mods.iter().filter(|m| m.0 == SPELL_AURA_MOD_MELEE_HASTE).fold(1.0f32, |acc, m| acc * (100.0 + m.1 as f32) / 100.0);
        let ap: i32 = mods.iter().filter(|m| m.0 == SPELL_AURA_MOD_ATTACK_POWER).map(|m| m.1).sum();
        for (hand, time) in base.attack_time.iter().enumerate() {
            let t = if haste > 0.0 { time / haste } else { *time };
            f.set_f32(UNIT_FIELD_BASEATTACKTIME + hand as u16, t);
            let extra = ap as f32 / 14.0 * (time / 1000.0);
            let (lo, hi) = (base.damage[2 * hand], base.damage[2 * hand + 1]);
            let (flo, fhi) = if hand == 0 {
                (UNIT_FIELD_MINDAMAGE, UNIT_FIELD_MAXDAMAGE)
            } else {
                (UNIT_FIELD_MINOFFHANDDAMAGE, UNIT_FIELD_MAXOFFHANDDAMAGE)
            };
            if lo > 0.0 || hi > 0.0 {
                f.set_f32(flo, (lo + extra).max(0.0));
                f.set_f32(fhi, (hi + extra).max(0.0));
            }
        }
        if mods.is_empty() {
            self.creature_base.remove(&index);
        }
        self.pending_values.insert(index);
    }

    /** @brief `RemoveAllAurasOnDeath` for a creature, and its stats back to normal. */
    pub(super) fn creature_auras_on_death(&mut self, index: usize) {
        let game = &self.game;
        let Some(c) = self.creatures.unit_mut(index) else { return };
        let Some(ua) = c.auras.as_mut() else { return };
        let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        ua.remove_all_on_death(&ad);
        ua.events.clear();
        ua.packets.clear();
        let ua = c.auras.take().expect("auras");
        creature_aura_fields(&mut c.fields, &ua);
        c.auras = Some(ua);
        self.recalc_creature_stats(index);
    }

    /** @brief A harmful spell landed or missed: the creature turns on the caster, the leash extends. */
    fn spell_aggro(&mut self, index: usize, caster: u64, now: i64) {
        let Some(c) = self.creatures.unit_mut(index) else { return };
        if let Some(f) = &mut c.fight {
            f.leash_ext = now;
            return;
        }
        self.creature_attack_start(index, caster, now);
        self.pending_values.insert(index);
    }
}
