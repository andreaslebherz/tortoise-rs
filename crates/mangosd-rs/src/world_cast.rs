/*!
 * @brief Player spell casts (spell pipeline slice S2): CMSG_CAST_SPELL and CMSG_CANCEL_CAST, `Spell::prepare`
 * (in-progress, power cost, the `CheckCast` subset below, cast time, SMSG_SPELL_START, global cooldown), the
 * per-tick `Spell::update` (timer, movement interrupt, vanished target), `Spell::cast` (checks again, power
 * taken, cooldowns, SMSG_SPELL_GO) and the interrupt packets. Effects: spells that only apply auras to the
 * caster go through the aura engine; every other effect waits for slice S4 and is reported once.
 *
 * `CheckCast` subset, in C++ order: standing, cooldowns, alive, global cooldown, caster aura state, target
 * dead-only/level limits, line of sight, then range and power.
 */

use std::collections::{BTreeSet, HashMap};

use tw_game::aura::AuraData;
use tw_game::cast::{self, CastTargets};
use tw_game::defines::attr::*;
use tw_game::defines::cast_result::*;
use tw_game::defines::target_flag::TARGET_FLAG_SELF;
use tw_proto::update_fields::unit::*;

use super::combat::{f32_field, los, terrain_around};
use super::*;

const SPELL_EFFECT_APPLY_AURA: u32 = 6;
const SPELL_EFFECT_CHARGE: u32 = 96;
const TARGET_UNIT_CASTER: u32 = 1;
/** @brief `SPELL_INTERRUPT_FLAG_MOVEMENT`. */
const SPELL_INTERRUPT_FLAG_MOVEMENT: u32 = 0x01;
/** @brief `SPELL_RANGE_IDX_SELF_ONLY` and `SPELL_RANGE_IDX_COMBAT`. */
const RANGE_SELF_ONLY: u32 = 1;
const RANGE_COMBAT: u32 = 2;
const CAST_FLAG_UNKNOWN2: u32 = 0x02;
const CAST_FLAG_UNKNOWN9: u32 = 0x100;
const NO_FACING_CHECKS_DISTANCE: f32 = 1.4;

/** @brief A cast in progress (`Spell` in SPELL_STATE_PREPARING). */
#[derive(Clone, Debug)]
pub struct Cast {
    pub spell: u32,
    pub targets: CastTargets,
    /** @brief Remaining cast time in ms (0: cast on the next update). */
    pub timer: i32,
    pub power_cost: u32,
    /** @brief Where the cast started (movement interrupt). */
    pub start: [f32; 3],
    /** @brief Tells casts apart (C++ compares `Spell*`); never 0. */
    pub serial: u64,
    /** @brief `m_casttime`: the full cast time, the cap of pushback. */
    pub cast_time: i32,
    /** @brief `m_delayAtDamageCount`. */
    pub delay_count: u8,
}

/** @brief Cast state of a player. */
#[derive(Clone, Debug, Default)]
pub struct Casting {
    pub current: Option<Cast>,
    /** @brief Next-swing spell (`CURRENT_MELEE_SPELL`), cast by the next main-hand swing. */
    pub melee: Option<Cast>,
    /** @brief The last `finish_cast` went through (`isSuccessCast`). */
    pub last_ok: bool,
    /** @brief `m_spellCooldowns`: spell -> (end, category end, category) in unix seconds. */
    pub cooldowns: HashMap<u32, (i64, i64, u32)>,
    /** @brief Global cooldowns: start recovery category -> end in world ms. */
    pub global: HashMap<u32, u64>,
    /** @brief Effects reported once as not ported yet. */
    pub reported: BTreeSet<u32>,
    /** @brief The channel in progress (`CURRENT_CHANNELED_SPELL`). */
    pub channel: Option<super::channel::Channel>,
    /** @brief World ms at which an ended channel's fields are reset (`ChannelResetEvent`). */
    pub channel_reset: Option<u64>,
}

impl Casting {
    /** @brief `HasSpellCooldown` or `HasSpellCategoryCooldown`. */
    fn on_cooldown(&self, spell: u32, category: u32, now: i64) -> bool {
        if self.cooldowns.get(&spell).is_some_and(|c| c.0 > now) {
            return true;
        }
        category != 0 && self.cooldowns.values().any(|c| c.2 == category && c.1 > now)
    }
}

/** @brief The spell only applies auras, all on the caster. */
fn self_aura_only(s: &tw_game::spell::SpellEntry) -> bool {
    let mut any = false;
    for i in 0..3 {
        match s.effect[i] {
            0 => {}
            SPELL_EFFECT_APPLY_AURA if s.effect_implicit_target_a[i] == TARGET_UNIT_CASTER => any = true,
            _ => return false,
        }
    }
    any
}

/** @brief The aura effects of a spell that land on the caster itself (`TARGET_UNIT_CASTER`). */
fn caster_aura_mask(s: &tw_game::spell::SpellEntry) -> u32 {
    (0..3).filter(|&i| s.effect[i] == SPELL_EFFECT_APPLY_AURA && s.effect_implicit_target_a[i] == TARGET_UNIT_CASTER).fold(0, |m, i| m | 1 << i)
}

/** @brief A friendly buff cast on oneself (target self or none): every effect applies an aura (plain or
 * area) on a target the caster stands for when alone (`self_effect_mask`). */
fn self_buff(s: &tw_game::spell::SpellEntry, store: &tw_game::spell::SpellStore, target: u64, me: u64) -> bool {
    if target != 0 && target != me {
        return false;
    }
    if !s.is_positive_spell(store) {
        return false;
    }
    let mask = tw_game::aura::self_effect_mask(s);
    let mut any = false;
    for (i, &e) in s.effect.iter().enumerate() {
        if e == 0 {
            continue;
        }
        use tw_game::defines::effect::{SPELL_EFFECT_ENERGIZE, SPELL_EFFECT_HEAL};
        let aura = e == SPELL_EFFECT_APPLY_AURA || tw_game::spell::is_area_aura_effect(e);
        // Energize and heal effects on oneself are handled next to the auras.
        if !(aura || e == SPELL_EFFECT_ENERGIZE || e == SPELL_EFFECT_HEAL) || mask & (1 << i) == 0 {
            return false;
        }
        any |= aura;
    }
    any
}

/** @brief SMSG_SPELL_FAILED_OTHER (`SendInterrupted`): caster guid, spell. */
pub(super) fn interrupted(guid: u64, spell: u32) -> Packet {
    let mut b = guid.to_le_bytes().to_vec();
    b.extend_from_slice(&spell.to_le_bytes());
    Packet::new(op::SMSG_SPELL_FAILED_OTHER, b)
}

impl World {
    /** @brief CMSG_CAST_SPELL: spell id, then the targets. */
    pub(super) fn cast_spell_handler(&mut self, account: u32, body: &[u8]) -> Vec<Packet> {
        if body.len() < 4 {
            return Vec::new();
        }
        let spell = u32::from_le_bytes([body[0], body[1], body[2], body[3]]);
        let Some((mut targets, _)) = CastTargets::read(&body[4..]) else { return Vec::new() };
        let Some(passive) = self.game.spells.get(spell).map(|s| s.attributes & SPELL_ATTR_PASSIVE != 0) else {
            return Vec::new();
        };
        let Some(p) = self.player_mut(account) else { return Vec::new() };
        if !p.book.has_active_spell(spell) || passive {
            eprintln!("mangosd-rs: {} casts spell {spell} without knowing it", p.name);
            return Vec::new();
        }
        if targets.mask == TARGET_FLAG_SELF {
            targets.unit = p.guid;
            targets.dest = Some([p.movement.pos[0], p.movement.pos[1], p.movement.pos[2]]);
        }
        self.prepare_cast(account, spell, targets)
    }

    /** @brief CMSG_CANCEL_CAST: cancels the current cast of that spell. */
    pub(super) fn cancel_cast_handler(&mut self, account: u32, body: &[u8]) -> Vec<Packet> {
        let spell = body.get(..4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        if self.player_mut(account).and_then(|p| p.casting.current.as_ref()).is_some_and(|c| c.spell == spell) {
            return self.cancel_cast(account);
        }
        if let Some(p) = self.player_mut(account)
            && p.casting.melee.as_ref().is_some_and(|c| c.spell == spell)
        {
            p.casting.melee = None;
            let guid = p.guid;
            self.send_to_viewers(guid, &interrupted(guid, spell));
            return vec![Packet::new(op::SMSG_CAST_RESULT, cast::cast_result(spell, SPELL_FAILED_INTERRUPTED))];
        }
        Vec::new()
    }

    /** @brief `Spell::prepare` for a player cast. */
    fn prepare_cast(&mut self, account: u32, spell: u32, targets: CastTargets) -> Vec<Packet> {
        let Some(s) = self.game.spells.get(spell).cloned() else { return Vec::new() };
        let next_swing = s.attributes & (SPELL_ATTR_ON_NEXT_SWING_1 | SPELL_ATTR_ON_NEXT_SWING_2) != 0;
        self.cast_serial += 1;
        let serial_now = self.cast_serial;
        let Some(p) = self.player_mut(account) else { return Vec::new() };
        if p.casting.current.is_some() && !next_swing {
            return vec![Packet::new(op::SMSG_CAST_RESULT, cast::cast_result(spell, SPELL_FAILED_SPELL_IN_PROGRESS))];
        }
        if next_swing {
            // Prepared into the melee slot (a queued one is replaced); the next main-hand swing casts it.
            let cost = self.power_cost(account, &s);
            let result = self.check_cast(account, &s, &targets, cost, true);
            if result != SPELL_CAST_OK {
                return vec![Packet::new(op::SMSG_CAST_RESULT, cast::cast_result(spell, result))];
            }
            let Some(p) = self.player_mut(account) else { return Vec::new() };
            let guid = p.guid;
            let start = [p.movement.pos[0], p.movement.pos[1], p.movement.pos[2]];
            let start_packet = Packet::new(op::SMSG_SPELL_START, cast::spell_start(guid, spell, CAST_FLAG_UNKNOWN2, 0, &targets));
            p.casting.melee = Some(Cast { spell, targets, timer: 0, power_cost: cost, start, serial: serial_now, cast_time: 0, delay_count: 0 });
            self.send_to_viewers(guid, &start_packet);
            return Vec::new();
        }
        let cost = self.power_cost(account, &s);
        let result = self.check_cast(account, &s, &targets, cost, true);
        if result != SPELL_CAST_OK {
            return vec![Packet::new(op::SMSG_CAST_RESULT, cast::cast_result(spell, result))];
        }
        // SetCurrentCastedSpell: a new cast interrupts the channel.
        self.cancel_channel(account);
        let cast_time = self.cast_time(account, &s);
        let ms = u64::from(self.world_ms());
        let Some(p) = self.player_mut(account) else { return Vec::new() };
        let guid = p.guid;
        let start = [p.movement.pos[0], p.movement.pos[1], p.movement.pos[2]];
        // TriggerGlobalCooldown: 1.0..1.5 s windows scale with cast speed.
        let mut gcd = s.start_recovery_time as i32;
        if gcd != 0 {
            if (1000..=1500).contains(&gcd) {
                gcd = ((gcd as f32 * f32_field(&p.fields, UNIT_MOD_CAST_SPEED)) as i32).clamp(1000, 1500);
            }
            p.casting.global.insert(s.start_recovery_category, ms + gcd as u64);
        }
        let start_packet = Packet::new(
            op::SMSG_SPELL_START,
            cast::spell_start(guid, spell, CAST_FLAG_UNKNOWN2, cast_time, &targets),
        );
        p.casting.current = Some(Cast {
            spell,
            targets,
            timer: cast_time as i32,
            power_cost: cost,
            start,
            serial: serial_now,
            cast_time: cast_time as i32,
            delay_count: 0,
        });
        self.send_to_viewers(guid, &start_packet);
        Vec::new()
    }

    /** @brief `Spell::CalculatePowerCost` for a player. */
    fn power_cost(&mut self, account: u32, s: &tw_game::spell::SpellEntry) -> u32 {
        let Some(p) = self.sessions.get(&account).and_then(|x| x.player.as_ref()) else { return 0 };
        Self::spell_power_cost(&self.game, p, s)
    }

    /** @brief `Spell::CalculatePowerCost` of a player's spell. */
    pub(super) fn spell_power_cost(game: &tw_game::data::GameData, p: &InWorld, s: &tw_game::spell::SpellEntry) -> u32 {
        let f = &p.fields;
        let skill = game.maps.skill_line_of_spell(s.id).map(|sk| p.stats.skill_value(sk));
        let inputs = cast::PowerInputs {
            level: f.get(UNIT_FIELD_LEVEL),
            spell_rank: cast::spell_rank(s, true, f.get(UNIT_FIELD_LEVEL), skill),
            health: f.get(UNIT_FIELD_HEALTH),
            create_health: f.get(UNIT_FIELD_BASE_HEALTH),
            create_mana: f.get(UNIT_FIELD_BASE_MANA),
            power: std::array::from_fn(|i| f.get(UNIT_FIELD_POWER1 + i as u16)),
            max_power: std::array::from_fn(|i| f.get(UNIT_FIELD_MAXPOWER1 + i as u16)),
            cost_modifier: std::array::from_fn(|i| f.get(UNIT_FIELD_POWER_COST_MODIFIER + i as u16) as i32),
            cost_multiplier: std::array::from_fn(|i| f32_field(f, UNIT_FIELD_POWER_COST_MULTIPLIER + i as u16)),
            from_item: false,
        };
        let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        let auras = &p.auras;
        cast::power_cost(s, &inputs, &mut |op, v| auras.apply_spell_mod_i32(&ad, s, op, v)).unwrap_or(0)
    }

    /** @brief `SpellEntry::GetCastTime` for a player. */
    fn cast_time(&mut self, account: u32, s: &tw_game::spell::SpellEntry) -> u32 {
        let game = &self.game;
        let Some(p) = self.sessions.get(&account).and_then(|x| x.player.as_ref()) else { return 0 };
        let f = &p.fields;
        let skill = game.maps.skill_line_of_spell(s.id).map(|sk| p.stats.skill_value(sk));
        let inputs = cast::CastTimeInputs {
            spell_rank: cast::spell_rank(s, true, f.get(UNIT_FIELD_LEVEL), skill),
            cast_speed: f32_field(f, UNIT_MOD_CAST_SPEED),
            ranged_speed_pct: 1.0,
            ranged_spell: false,
            auto_repeat: false,
        };
        let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        let auras = &p.auras;
        cast::cast_time(&game.cast, s, &inputs, &mut |op, v| auras.apply_spell_mod_i32(&ad, s, op, v))
    }

    /** @brief `SpellEntry::GetErrorAtShapeshiftedCast`. */
    fn shapeshift_error(&self, s: &tw_game::spell::SpellEntry, form: u32) -> u32 {
        use tw_game::defines::effect::SPELL_EFFECT_LEARN_SPELL;
        if self.game.maps.talent_cost(s.id) > 0 && s.effect.contains(&SPELL_EFFECT_LEARN_SPELL) {
            return SPELL_CAST_OK;
        }
        let stance = if form != 0 { 1u32 << (form - 1) } else { 0 };
        if stance & s.stances_not != 0 {
            return SPELL_FAILED_NOT_SHAPESHIFT;
        }
        if stance & s.stances != 0 {
            return SPELL_CAST_OK;
        }
        // Forms whose flags1 bit 1 is clear act as shapeshifted.
        let shifted = form > 0 && self.game.shapeshift_flags.get(&form).is_some_and(|f| f & 1 == 0);
        if shifted {
            if s.attributes & SPELL_ATTR_NOT_SHAPESHIFT != 0 {
                return SPELL_FAILED_NOT_SHAPESHIFT;
            }
            if s.stances != 0 {
                return SPELL_FAILED_ONLY_SHAPESHIFT;
            }
        } else if s.attributes_ex2 & tw_game::defines::attr_ex2::SPELL_ATTR_EX2_NOT_NEED_SHAPESHIFT == 0 && s.stances != 0 {
            return SPELL_FAILED_ONLY_SHAPESHIFT;
        }
        SPELL_CAST_OK
    }

    /** @brief The `CheckCast` subset (`strict` at prepare), then `CheckRange` and `CheckPower`. */
    fn check_cast(&mut self, account: u32, s: &tw_game::spell::SpellEntry, t: &CastTargets, cost: u32, strict: bool) -> u32 {
        let now = unix_now();
        let ms = u64::from(self.world_ms());
        let Some(p) = self.sessions.get(&account).and_then(|x| x.player.as_ref()) else { return SPELL_FAILED_ERROR };
        let standing = p.fields.get(UNIT_FIELD_BYTES_1) & 0xFF == 0;
        if !standing && s.attributes & SPELL_ATTR_CASTABLE_WHILE_SITTING == 0 {
            return SPELL_FAILED_NOT_STANDING;
        }
        if p.casting.on_cooldown(s.id, s.category, now) {
            return if s.attributes & SPELL_ATTR_DISABLED_WHILE_ACTIVE != 0 { SPELL_FAILED_DONT_REPORT } else { SPELL_FAILED_NOT_READY };
        }
        if p.combat.dead && s.attributes & SPELL_ATTR_CASTABLE_WHILE_DEAD == 0 {
            return SPELL_FAILED_CASTER_DEAD;
        }
        if strict && s.start_recovery_category != 0 && p.casting.global.get(&s.start_recovery_category).is_some_and(|&e| e > ms) {
            return if s.attributes & SPELL_ATTR_DISABLED_WHILE_ACTIVE != 0 { SPELL_FAILED_DONT_REPORT } else { SPELL_FAILED_NOT_READY };
        }
        // IsNonCombatSpell (Charge and the like) while in combat.
        if strict && s.attributes & SPELL_ATTR_CANT_USED_IN_COMBAT != 0 && p.fields.get(UNIT_FIELD_FLAGS) & 0x0008_0000 != 0 {
            return SPELL_FAILED_AFFECTING_COMBAT;
        }
        if strict {
            let r = self.shapeshift_error(s, p.auras.form);
            if r != SPELL_CAST_OK {
                return r;
            }
            // HasMorePowerfulSpellActive (POWERFUL_CHAIN groups), widened to higher ranks of the same chain
            // on self: deliberate deviation from C++ (which takes the mana and drops the aura), as on retail 1.12.
            if (t.unit == 0 || t.unit == p.guid)
                && (self_aura_only(s) || self_buff(s, &self.game.spells, t.unit, p.guid))
                && s.is_positive_spell(&self.game.spells)
            {
                let rules = &self.game.rules;
                let maps = &self.game.maps;
                let bounced = p.auras.holders.iter().any(|h| {
                    self.game.spells.get(h.spell).is_some_and(|o| {
                        let chain = tw_game::spell_rules::is_rank_spell_due_to_spell(maps, s, o)
                            && tw_game::spell_rules::compare_aura_ranks(s, o) < 0;
                        let group = rules.group_stack_rule(maps, o.id, s.id);
                        chain || (group.0 == tw_game::spell_rules::StackRule::PowerfulChain && rules.is_more_powerful(o.id, s.id, group.1))
                    })
                });
                if bounced {
                    return SPELL_FAILED_AURA_BOUNCED;
                }
            }
        }
        let Some(p) = self.sessions.get(&account).and_then(|x| x.player.as_ref()) else { return SPELL_FAILED_ERROR };
        if s.caster_aura_state != 0 && p.auras.aura_state & (1 << (s.caster_aura_state - 1)) == 0 {
            return SPELL_FAILED_CASTER_AURASTATE;
        }
        // NeedsComboPoints with an explicit unit target: it must be the combo target (warriors: Overpower).
        use tw_game::defines::attr_ex::{SPELL_ATTR_EX_REQ_COMBO_POINTS, SPELL_ATTR_EX_REQ_TARGET_COMBO_POINTS};
        if s.attributes_ex & (SPELL_ATTR_EX_REQ_TARGET_COMBO_POINTS | SPELL_ATTR_EX_REQ_COMBO_POINTS) != 0
            && tw_game::aura::is_explicit_unit_target(s.effect_implicit_target_a[0])
            && (t.unit == 0 || t.unit != p.combat.combo_target)
        {
            return if p.class == 1 { SPELL_FAILED_BAD_TARGETS } else { SPELL_FAILED_NO_COMBO_POINTS };
        }
        let p_pos = [p.movement.pos[0], p.movement.pos[1], p.movement.pos[2]];
        let p_orientation = p.movement.pos[3];
        let p_reach = f32_field(&p.fields, UNIT_FIELD_COMBATREACH);
        let p_power = std::array::from_fn::<u32, 5, _>(|i| p.fields.get(UNIT_FIELD_POWER1 + i as u16));
        let p_health = p.fields.get(UNIT_FIELD_HEALTH);
        let map = p.map;
        let self_target = t.unit == p.guid;
        // The unit target: a creature, or another player for friendly spells (no PvP yet).
        let ally = if t.unit != 0 && !self_target { self.account_of(t.unit) } else { None };
        if ally.is_some() && !s.is_positive_spell(&self.game.spells) {
            return SPELL_FAILED_BAD_TARGETS;
        }
        let target = if let Some(ally) = ally {
            self.sessions.get(&ally).and_then(|x| x.player.as_ref()).filter(|o| o.map == map).map(|o| {
                let f = &o.fields;
                let low = u64::from(f.get(UNIT_FIELD_HEALTH)) * 5 <= u64::from(f.get(UNIT_FIELD_MAXHEALTH));
                (
                    [o.movement.pos[0], o.movement.pos[1], o.movement.pos[2]],
                    !o.combat.dead,
                    f.get(UNIT_FIELD_LEVEL),
                    f32_field(f, UNIT_FIELD_COMBATREACH),
                    low,
                )
            })
        } else if t.unit != 0 && !self_target {
            let ms32 = self.world_ms();
            self.creatures.index_of(t.unit).and_then(|i| {
                let c = self.creatures.unit_mut(i)?;
                let q = c.position(ms32);
                let low = u64::from(c.fields.get(UNIT_FIELD_HEALTH)) * 5 <= u64::from(c.fields.get(UNIT_FIELD_MAXHEALTH));
                Some(([q[0], q[1], q[2]], c.died_at.is_none(), c.fields.get(UNIT_FIELD_LEVEL), f32_field(&c.fields, UNIT_FIELD_COMBATREACH), low))
            })
        } else {
            None
        };
        if t.unit != 0 && !self_target && target.is_none() {
            return SPELL_FAILED_BAD_TARGETS;
        }
        if let Some((pos, alive, level, reach, health_pct20)) = target {
            // CanTargetAliveState (death-only spells are not handled yet).
            if !alive && s.attributes_ex2 & tw_game::defines::attr_ex2::SPELL_ATTR_EX2_CAN_TARGET_DEAD == 0 {
                return SPELL_FAILED_BAD_TARGETS;
            }
            if s.min_target_level > 0 && level < s.min_target_level {
                return SPELL_FAILED_LOWLEVEL;
            }
            if s.max_target_level > 0 && level > s.max_target_level {
                return SPELL_FAILED_HIGHLEVEL;
            }
            // TargetAuraState of a creature: only AURA_STATE_HEALTHLESS_20_PERCENT (Execute) is known here.
            if s.target_aura_state == 2 && !(health_pct20) {
                return SPELL_FAILED_TARGET_AURASTATE;
            }
            if s.attributes_ex2 & tw_game::defines::attr_ex2::SPELL_ATTR_EX2_IGNORE_LOS == 0 {
                let terrain = terrain_around(&mut self.terrain, &self.data_dir, map, &[p_pos, pos]);
                if !los(terrain, p_pos, pos) {
                    return SPELL_FAILED_LINE_OF_SIGHT;
                }
            }
            // CheckRange.
            let d = ((pos[0] - p_pos[0]).powi(2) + (pos[1] - p_pos[1]).powi(2) + (pos[2] - p_pos[2]).powi(2)).sqrt();
            let facing = {
                let d2 = ((pos[0] - p_pos[0]).powi(2) + (pos[1] - p_pos[1]).powi(2)).sqrt();
                d2 < NO_FACING_CHECKS_DISTANCE || !super::combat::behind([p_pos[0], p_pos[1], p_pos[2], p_orientation], pos)
            };
            match s.range_index {
                RANGE_SELF_ONLY => {}
                RANGE_COMBAT => {
                    if !facing {
                        return SPELL_FAILED_UNIT_NOT_INFRONT;
                    }
                    let melee = (p_reach + reach + 4.0 / 3.0).max(5.0);
                    if d > melee {
                        return SPELL_FAILED_OUT_OF_RANGE;
                    }
                }
                _ => {
                    let (min, max) = self.game.cast.range(s);
                    let max = max + if strict { 1.25 } else { 6.25 };
                    let dist = (d - p_reach - reach).max(0.0);
                    if dist > max {
                        return SPELL_FAILED_OUT_OF_RANGE;
                    }
                    if min != 0.0 && dist < min {
                        return SPELL_FAILED_TOO_CLOSE;
                    }
                }
            }
        }
        // CheckPower.
        match s.power_type {
            cast::POWER_HEALTH if p_health <= cost => SPELL_FAILED_CASTER_AURASTATE,
            pt if pt < 5 && p_power[pt as usize] < cost => SPELL_FAILED_NO_POWER,
            _ => SPELL_CAST_OK,
        }
    }

    /** @brief `Spell::cancel` of a preparing cast: interrupt packets, global cooldown lifted. */
    pub(super) fn cancel_cast(&mut self, account: u32) -> Vec<Packet> {
        let Some(p) = self.player_mut(account) else { return Vec::new() };
        let Some(c) = p.casting.current.take() else { return Vec::new() };
        let guid = p.guid;
        let gcd = self.game.spells.get(c.spell).filter(|s| s.start_recovery_time != 0).map(|s| s.start_recovery_category);
        if let Some(category) = gcd
            && let Some(p) = self.player_mut(account)
        {
            p.casting.global.remove(&category);
        }
        self.send_to_viewers(guid, &interrupted(guid, c.spell));
        vec![Packet::new(op::SMSG_CAST_RESULT, cast::cast_result(c.spell, SPELL_FAILED_INTERRUPTED))]
    }

    /** @brief `Spell::update` for every casting player: target gone, movement interrupt, timer, cast. */
    pub(super) fn update_casts(&mut self) {
        let dt = TICK.as_millis() as i32;
        let accounts: Vec<u32> = self.sessions.keys().copied().collect();
        for account in accounts {
            self.update_channel(account, dt);
            let Some(p) = self.player_mut(account) else { continue };
            let Some(c) = p.casting.current.clone() else { continue };
            let guid = p.guid;
            let pos = p.movement.pos;
            let mut out = Vec::new();
            if c.targets.unit != 0
                && c.targets.unit != guid
                && self.creatures.index_of(c.targets.unit).is_none()
                && self.account_of(c.targets.unit).is_none()
            {
                out = self.cancel_cast(account);
            } else if let Some(s) = self.game.spells.get(c.spell)
                && c.timer != 0
                && ((c.start[0] - pos[0]).abs() > 0.5 || (c.start[1] - pos[1]).abs() > 0.5 || (c.start[2] - pos[2]).abs() > 0.5)
                // A preparing cast stops on movement only with SPELL_INTERRUPT_FLAG_MOVEMENT.
                && s.interrupt_flags & SPELL_INTERRUPT_FLAG_MOVEMENT != 0
            {
                out = self.cancel_cast(account);
            } else {
                let p = self.player_mut(account).expect("player");
                let timer = (c.timer - dt).max(0);
                if let Some(cur) = p.casting.current.as_mut() {
                    cur.timer = timer;
                }
                if timer == 0 {
                    out = self.finish_cast(account);
                }
            }
            if let Some(s) = self.sessions.get_mut(&account) {
                s.outbox.extend(out);
            }
        }
    }

    /** @brief `Spell::cast` + `handle_immediate` for a player's prepared cast. */
    fn finish_cast(&mut self, account: u32) -> Vec<Packet> {
        let Some(c) = self.player_mut(account).and_then(|p| p.casting.current.take()) else { return Vec::new() };
        self.finish_cast_of(account, c)
    }

    /** @brief The queued next-swing spell on the swing's target; `last_ok` tells whether it replaced the swing. */
    pub(super) fn finish_melee_cast(&mut self, account: u32, target: u64) -> Vec<Packet> {
        let Some(mut c) = self.player_mut(account).and_then(|p| p.casting.melee.take()) else { return Vec::new() };
        c.targets.unit = target;
        self.finish_cast_of(account, c)
    }

    /** @brief `Spell::cast` + `handle_immediate` of a prepared cast taken out of its slot. */
    fn finish_cast_of(&mut self, account: u32, c: Cast) -> Vec<Packet> {
        // Auras the cast puts on the caster read its current values (value hooks).
        self.refresh_self_values(account);
        if let Some(p) = self.player_mut(account) {
            p.casting.last_ok = false;
        }
        let Some(s) = self.game.spells.get(c.spell).cloned() else { return Vec::new() };
        let cost = self.power_cost(account, &s);
        let result = self.check_cast(account, &s, &c.targets, cost, false);
        if result != SPELL_CAST_OK {
            let p = self.player_mut(account).expect("player");
            let guid = p.guid;
            self.send_to_viewers(guid, &interrupted(guid, c.spell));
            return vec![Packet::new(op::SMSG_CAST_RESULT, cast::cast_result(c.spell, result))];
        }
        let now = unix_now();
        let game = &self.game;
        let p = self.sessions.get_mut(&account).and_then(|x| x.player.as_mut()).expect("player");
        p.casting.last_ok = true;
        let combo_spell = s.attributes_ex
            & (tw_game::defines::attr_ex::SPELL_ATTR_EX_REQ_TARGET_COMBO_POINTS | tw_game::defines::attr_ex::SPELL_ATTR_EX_REQ_COMBO_POINTS)
            != 0;
        // SendSpellCooldown -> AddSpellAndCategoryCooldowns (seconds; the client runs its own timer).
        if s.attributes & (SPELL_ATTR_DISABLED_WHILE_ACTIVE | SPELL_ATTR_PASSIVE) == 0 {
            let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
            let (mut rec, mut catrec) = (s.recovery_time as i32, s.category_recovery_time as i32);
            if rec > 0 {
                p.auras.apply_spell_mod_i32(&ad, &s, tw_game::defines::spellmod::SPELLMOD_COOLDOWN, &mut rec);
            }
            if catrec > 0 {
                p.auras.apply_spell_mod_i32(&ad, &s, tw_game::defines::spellmod::SPELLMOD_COOLDOWN, &mut catrec);
            }
            let (rec, catrec) = (rec.max(0) as i64, catrec.max(0) as i64);
            if rec != 0 || catrec != 0 {
                let cat_end = if catrec != 0 { now + catrec / 1000 } else { 0 };
                let end = if rec != 0 { now + rec / 1000 } else { cat_end };
                if end > 0 {
                    p.casting.cooldowns.insert(s.id, (end, cat_end, s.category));
                }
            }
        }
        // TakePower.
        if s.power_type < 5 && c.power_cost > 0 {
            let i = UNIT_FIELD_POWER1 + s.power_type as u16;
            p.fields.set(i, p.fields.get(i).saturating_sub(c.power_cost));
            if s.power_type == 0 {
                p.regen.last_mana_use = super::auras::LAST_MANA_USE_MS;
            }
        } else if s.power_type == cast::POWER_HEALTH && c.power_cost > 0 {
            p.fields.set(UNIT_FIELD_HEALTH, p.fields.get(UNIT_FIELD_HEALTH).saturating_sub(c.power_cost));
        }
        let guid = p.guid;
        // SendCastResult comes before SendSpellGo: queue it ahead of the viewers' copies.
        if let Some(session) = self.sessions.get_mut(&account) {
            session.outbox.push(Packet::new(op::SMSG_CAST_RESULT, cast::cast_result(s.id, SPELL_CAST_OK)));
        }
        let mut out = Vec::new();
        // FillTargetMap -> AddUnitTarget: creature targets of a harmful spell (the unit target, or every enemy
        // around the caster for area spells) get their crit and hit rolls.
        let area = super::spell::area_radius(&s, &self.game.cast);
        let targets: Vec<u64> = if let Some(radius) = area {
            self.enemies_around(account, radius)
        } else if c.targets.unit != 0 && c.targets.unit != guid && super::spell::deals_school_damage(&s, &self.game.spells) {
            vec![c.targets.unit]
        } else {
            Vec::new()
        };
        let mut rolls: Vec<(u64, bool, u8)> = Vec::new();
        for t in targets {
            if let Some((crit, miss)) = self.roll_spell_target(account, &s, t) {
                rolls.push((t, crit, miss));
            }
        }
        let rolled = (!rolls.is_empty() || area.is_some()).then_some(());
        let (mut hits, mut misses): (Vec<u64>, Vec<(u64, u8)>) = (Vec::new(), Vec::new());
        for &(t, _, miss) in &rolls {
            if miss != 0 {
                misses.push((t, miss));
            } else {
                hits.push(t);
            }
        }
        if rolls.is_empty() && area.is_none() && c.targets.unit != 0 {
            hits.push(c.targets.unit);
        }
        let go = Packet::new(op::SMSG_SPELL_GO, cast::spell_go(guid, s.id, CAST_FLAG_UNKNOWN9, &hits, &misses, &c.targets));
        let game = &self.game;
        let p = self.sessions.get_mut(&account).and_then(|x| x.player.as_mut()).expect("player");
        let mut aura_packets = Vec::new();
        if self_aura_only(&s) || self_buff(&s, &game.spells, c.targets.unit, guid) {
            let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
            p.auras.cast_self(&ad, s.id, 0);
            tw_world::login_state::sync_auras(game, &mut p.auras, &mut p.stats, &mut p.fields);
            aura_packets = p.auras.packets.drain(..).map(|(o, b)| Packet::new(o, b)).collect();
        } else if let caster_auras = caster_aura_mask(&s)
            && caster_auras != 0
        {
            // A spell aimed at an enemy that also buffs its caster (TWoW Slice and Dice: a dummy on the
            // combo target, the haste aura on the caster).
            let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
            p.auras.cast_self_masked(&ad, s.id, 0, [None; 3], caster_auras);
            tw_world::login_state::sync_auras(game, &mut p.auras, &mut p.stats, &mut p.fields);
            aura_packets = p.auras.packets.drain(..).map(|(o, b)| Packet::new(o, b)).collect();
        } else if rolled.is_none()
            && !s.effect.contains(&tw_game::defines::effect::SPELL_EFFECT_HEAL)
            && !s.effect.contains(&tw_game::defines::effect::SPELL_EFFECT_ENERGIZE)
            && !s.effect.contains(&tw_game::defines::effect::SPELL_EFFECT_TRIGGER_SPELL)
            && !s.effect.contains(&SPELL_EFFECT_CHARGE)
            && p.casting.reported.insert(s.id)
        {
            eprintln!("mangosd-rs: spell {} ({}) cast; its effects {:?} are not ported yet", s.id, s.name, s.effect);
        }
        self.send_to_viewers(guid, &go);
        out.extend(aura_packets);
        if self_aura_only(&s) || self_buff(&s, &self.game.spells, c.targets.unit, guid) {
            self.add_absorb_bonus(account, &s, account);
        }
        for (t, crit, miss) in rolls {
            self.launch_spell_hit(account, &s, t, crit, miss);
        }
        if s.fits_family(tw_game::defines::family::SPELLFAMILY_WARRIOR, 1u64 << tw_game::defines::class_flag::CF_WARRIOR_EXECUTE)
            && s.effect[0] == tw_game::defines::effect::SPELL_EFFECT_DUMMY
            && c.targets.unit != 0
            && c.targets.unit != guid
        {
            self.cast_execute(account, &s, c.targets.unit);
        }
        // Friendly spells on another player: heals and auras land on that player.
        let ally = (c.targets.unit != 0 && c.targets.unit != guid).then(|| self.account_of(c.targets.unit)).flatten();
        if s.effect.contains(&tw_game::defines::effect::SPELL_EFFECT_HEAL) {
            if c.targets.unit == 0 || c.targets.unit == guid {
                self.heal_player(account, &s, account);
            } else if let Some(ally) = ally {
                self.heal_player(account, &s, ally);
            }
        }
        if let Some(ally) = ally
            && (0..3).any(|i| tw_game::spell::is_effect_applies_aura(s.effect[i]) && tw_game::aura::is_explicit_unit_target(s.effect_implicit_target_a[i]))
        {
            self.buff_player(account, &s, ally);
        }
        let energize_self = (0..3).any(|i| {
            s.effect[i] == tw_game::defines::effect::SPELL_EFFECT_ENERGIZE
                && (c.targets.unit == 0 || c.targets.unit == guid || s.effect_implicit_target_a[i] == TARGET_UNIT_CASTER)
        });
        if energize_self {
            self.self_energize(account, &s);
        }
        // Charge: the caster runs to the target (OnSpellLaunch); the triggered stun lands on the target.
        if s.effect.contains(&SPELL_EFFECT_CHARGE) && c.targets.unit != 0 && c.targets.unit != guid {
            self.launch_charge(account, c.targets.unit);
            for i in 0..3 {
                let trig = s.effect_trigger_spell[i];
                if s.effect[i] == tw_game::defines::effect::SPELL_EFFECT_TRIGGER_SPELL && trig != 0 && s.effect_implicit_target_a[i] != TARGET_UNIT_CASTER {
                    self.creature_spell_aura(account, trig, c.targets.unit);
                }
            }
        }
        if combo_spell {
            self.clear_combo_points(account);
        }
        if tw_game::spell_damage::is_channeled(&s) {
            let mut channel_targets = hits.clone();
            if channel_targets.is_empty() && (c.targets.unit == 0 || c.targets.unit == guid) {
                channel_targets.push(guid);
            }
            self.start_channel(account, &s, channel_targets);
        }
        // EffectTriggerSpell on the caster: triggered self buffs (Bloodrage's rage over time).
        for i in 0..3 {
            let trig = s.effect_trigger_spell[i];
            if s.effect[i] != tw_game::defines::effect::SPELL_EFFECT_TRIGGER_SPELL || trig == 0 || s.effect_implicit_target_a[i] != TARGET_UNIT_CASTER {
                continue;
            }
            let Some(ts) = self.game.spells.get(trig).cloned() else { continue };
            if self_aura_only(&ts) || self_buff(&ts, &self.game.spells, 0, guid) {
                let game = &self.game;
                let Some(p) = self.sessions.get_mut(&account).and_then(|x| x.player.as_mut()) else { break };
                let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
                p.auras.cast_self(&ad, trig, 0);
                tw_world::login_state::sync_auras(game, &mut p.auras, &mut p.stats, &mut p.fields);
                out.extend(p.auras.packets.drain(..).map(|(o, b)| Packet::new(o, b)));
            }
        }
        out
    }
}
