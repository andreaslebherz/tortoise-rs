/*!
 * @brief Runtime aura upkeep of players: holder durations and expiry (`SpellAuraHolder::Update`,
 * `_UpdateSpells`), right-click cancel (`HandleCancelAuraOpcode`), the in-combat state, and the 2 s regen
 * tick (`Player::RegenerateAll`: health, rage decay, energy, mana with the five-second rule).
 * Periodic aura ticks (damage, heal, energize) are not here yet.
 */

use tw_game::aura::UnitAuras;
use tw_game::defines::attr::*;
use tw_game::defines::attr_ex::SPELL_ATTR_EX_DONT_DISPLAY_IN_AURA_BAR;
use tw_game::defines::aura::*;
use tw_proto::update_fields::unit::*;

use super::*;

/** @brief `REGEN_TIME_FULL`. */
const REGEN_TIME_FULL: i32 = 2000;
/** @brief Five-second rule after spending mana (`SetLastManaUse`). */
pub(super) const LAST_MANA_USE_MS: u32 = 5000;
const UNIT_FLAG_IN_COMBAT: u32 = 0x0008_0000;
const POWER_MANA: u16 = 0;
const POWER_RAGE: u16 = 1;
const POWER_ENERGY: u16 = 3;

/** @brief Regen state of a player. */
#[derive(Clone, Debug, Default)]
pub struct Regen {
    /** @brief `m_regenTimer`. */
    pub timer: i32,
    /** @brief `m_carryHealthRegen`. */
    pub carry_health: f32,
    /** @brief `m_lastManaUseTimer`: ms left of the five-second rule. */
    pub last_mana_use: u32,
}

/** @brief `GetTotalAuraModifier`. */
fn total(a: &UnitAuras, ty: u32) -> i32 {
    a.holders.iter().flat_map(|h| h.auras.iter().flatten()).filter(|x| x.aura_type == ty).map(|x| x.amount).sum()
}

/** @brief `GetTotalAuraModifierByMiscValue`. */
fn total_misc(a: &UnitAuras, ty: u32, misc: i32) -> i32 {
    a.holders
        .iter()
        .flat_map(|h| h.auras.iter().flatten())
        .filter(|x| x.aura_type == ty && x.misc == misc)
        .map(|x| x.amount)
        .sum()
}

/** @brief `GetTotalAuraMultiplierByMiscValue`. */
fn multiplier_misc(a: &UnitAuras, ty: u32, misc: i32) -> f32 {
    a.holders
        .iter()
        .flat_map(|h| h.auras.iter().flatten())
        .filter(|x| x.aura_type == ty && x.misc == misc)
        .fold(1.0, |m, x| m * (100.0 + x.amount as f32) / 100.0)
}

fn has_type(a: &UnitAuras, ty: u32) -> bool {
    a.holders.iter().flat_map(|h| h.auras.iter().flatten()).any(|x| x.aura_type == ty)
}

/** @brief `Unit::GetRegenHPPerSpirit`. */
fn regen_hp_per_spirit(class: u8, spirit: f32) -> f32 {
    let r = match class {
        11 | 8 => spirit * 0.11 + 1.0,
        3 => spirit * 0.43 - 5.5,
        2 => spirit * 0.25,
        5 => spirit * 0.15 + 1.4,
        4 => spirit * 0.84 - 13.0,
        7 => spirit * 0.28 - 3.6,
        9 => spirit * 0.12 + 1.5,
        1 => spirit * 1.26 - 22.6,
        _ => 0.0,
    };
    r.max(0.0)
}

/** @brief `Unit::GetRegenMPPerSpirit` (per second). */
fn regen_mp_per_spirit(class: u8, spirit: f32) -> f32 {
    let v = match class {
        11 | 3 | 2 | 9 => spirit / 5.0 + 15.0,
        8 | 5 => spirit / 4.0 + 12.5,
        7 => spirit / 5.0 + 17.0,
        _ => 0.0,
    };
    v / 2.0
}

impl World {
    /** @brief Per tick: aura durations, expiry, combat flag, regen. */
    pub(super) fn update_auras(&mut self) {
        let dt = TICK.as_millis() as i32;
        let accounts: Vec<u32> = self.sessions.keys().copied().collect();
        for account in accounts {
            let in_combat = self.player_in_combat(account);
            let rates = self.combat_rates;
            let Some(p) = self.sessions.get_mut(&account).and_then(|s| s.player.as_mut()) else { continue };
            let flags = p.fields.get(UNIT_FIELD_FLAGS);
            let want = if in_combat { flags | UNIT_FLAG_IN_COMBAT } else { flags & !UNIT_FLAG_IN_COMBAT };
            if want != flags {
                p.fields.set(UNIT_FIELD_FLAGS, want);
            }
            // SpellAuraHolder::Update (periodic ticks of heals and energize), then remove the expired ones
            // (AURA_REMOVE_BY_EXPIRE).
            let mut ticks: Vec<(u32, u64, u32, i32, i32)> = Vec::new(); // spell, caster, aura type, amount, misc
            let dead = p.combat.dead;
            for h in &mut p.auras.holders {
                if h.duration > 0 {
                    h.duration = (h.duration - dt).max(0);
                }
                for a in h.auras.iter_mut().flatten() {
                    if a.periodic <= 0
                        || !matches!(a.aura_type, SPELL_AURA_PERIODIC_HEAL | SPELL_AURA_OBS_MOD_HEALTH | SPELL_AURA_PERIODIC_ENERGIZE)
                    {
                        continue;
                    }
                    a.tick_timer -= dt;
                    if a.tick_timer <= 0 {
                        a.tick_timer = if a.tick_timer < -a.periodic { 0 } else { a.tick_timer + a.periodic };
                        if !dead {
                            ticks.push((h.spell, h.caster, a.aura_type, a.amount, a.misc));
                        }
                    }
                }
            }
            let guid = p.guid;
            let mut logs = Vec::new();
            for (spell, caster, ty, amount, misc) in ticks {
                let amount = amount.max(0) as u32;
                let mut body = Vec::new();
                tw_game::spell_damage::pack_guid(&mut body, guid);
                tw_game::spell_damage::pack_guid(&mut body, caster);
                body.extend_from_slice(&spell.to_le_bytes());
                body.extend_from_slice(&1u32.to_le_bytes());
                body.extend_from_slice(&ty.to_le_bytes());
                match ty {
                    SPELL_AURA_PERIODIC_ENERGIZE => {
                        if !(0..5).contains(&misc) || p.fields.get(UNIT_FIELD_MAXPOWER1 + misc as u16) == 0 {
                            continue;
                        }
                        let i = UNIT_FIELD_POWER1 + misc as u16;
                        let max = p.fields.get(UNIT_FIELD_MAXPOWER1 + misc as u16);
                        p.fields.set(i, (p.fields.get(i) + amount).min(max));
                        body.extend_from_slice(&(misc as u32).to_le_bytes());
                        body.extend_from_slice(&amount.to_le_bytes());
                    }
                    _ => {
                        let max = p.fields.get(UNIT_FIELD_MAXHEALTH);
                        let heal = if ty == SPELL_AURA_OBS_MOD_HEALTH { max * amount / 100 } else { amount };
                        p.fields.set(UNIT_FIELD_HEALTH, (p.fields.get(UNIT_FIELD_HEALTH) + heal).min(max));
                        body.extend_from_slice(&heal.to_le_bytes());
                    }
                }
                logs.push(Packet::new(op::SMSG_PERIODICAURALOG, body));
            }
            for l in &logs {
                self.send_to_viewers(guid, l);
            }
            let game = &self.game;
            let Some(p) = self.sessions.get_mut(&account).and_then(|s| s.player.as_mut()) else { continue };
            let expired: Vec<u64> =
                p.auras.holders.iter().filter(|h| !(h.permanent || h.passive) && h.duration == 0).map(|h| h.serial).collect();
            if !expired.is_empty() {
                let ad = tw_game::aura::AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
                let slowed = expired.iter().any(|&serial| {
                    p.auras.holders.iter().any(|h| {
                        h.serial == serial
                            && h.auras.iter().flatten().any(|a| {
                                matches!(a.aura_type, SPELL_AURA_MOD_DECREASE_SPEED | SPELL_AURA_MOD_INCREASE_SPEED)
                            })
                    })
                });
                for serial in expired {
                    p.auras.remove_holder_by(&ad, serial, tw_game::aura::remove_mode::AURA_REMOVE_BY_EXPIRE);
                }
                tw_world::login_state::sync_auras(game, &mut p.auras, &mut p.stats, &mut p.fields);
                let mut packets: Vec<Packet> = p.auras.packets.drain(..).map(|(o, b)| Packet::new(o, b)).collect();
                if slowed {
                    packets.extend(self.send_speeds(account));
                }
                if let Some(s) = self.sessions.get_mut(&account) {
                    s.outbox.extend(packets);
                }
            }
            let speed = self.resend_changed_speeds(account);
            if let Some(s) = self.sessions.get_mut(&account) {
                s.outbox.extend(speed);
            }
            let Some(p) = self.sessions.get_mut(&account).and_then(|s| s.player.as_mut()) else { continue };
            p.regen.last_mana_use = p.regen.last_mana_use.saturating_sub(dt as u32);
            // UpdateReactives: the defense state and the Overpower mark last 4 s.
            let game = &self.game;
            let Some(p) = self.sessions.get_mut(&account).and_then(|s| s.player.as_mut()) else { continue };
            if p.combat.reactive_defense > 0 {
                p.combat.reactive_defense -= dt;
                if p.combat.reactive_defense <= 0 {
                    let ad = tw_game::aura::AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
                    p.auras.modify_aura_state(&ad, 1, false);
                    tw_world::login_state::sync_auras(game, &mut p.auras, &mut p.stats, &mut p.fields);
                    p.auras.packets.clear();
                }
            }
            let mut clear_combo = false;
            if p.combat.reactive_overpower > 0 {
                p.combat.reactive_overpower -= dt;
                clear_combo = p.combat.reactive_overpower <= 0 && p.class == 1;
            }
            if clear_combo {
                self.clear_combo_points(account);
            }
            let Some(p) = self.sessions.get_mut(&account).and_then(|s| s.player.as_mut()) else { continue };
            if p.combat.dead || p.fields.get(UNIT_FIELD_HEALTH) == 0 {
                p.regen.timer = 0;
                continue;
            }
            p.regen.timer -= dt;
            if p.regen.timer > 0 {
                continue;
            }
            Self::regenerate_all(p, &self.game.spells, in_combat, &rates);
        }
    }

    /** @brief `Player::RegenerateAll`. */
    fn regenerate_all(p: &mut InWorld, spell_store: &tw_game::spell::SpellStore, in_combat: bool, rates: &CombatRates) {
        use tw_game::scripts::spells;
        let a = &p.auras;
        let f = &mut p.fields;
        let spirit = f.get(UNIT_FIELD_STAT0 + 4) as f32;
        if !in_combat || has_type(a, SPELL_AURA_MOD_REGEN_DURING_COMBAT) || has_type(a, SPELL_AURA_MOD_HEALTH_REGEN_IN_COMBAT) {
            // RegenerateHealth.
            let (cur, max) = (f.get(UNIT_FIELD_HEALTH), f.get(UNIT_FIELD_MAXHEALTH));
            if cur < max {
                let mut add = 0.0f32;
                if !in_combat || has_type(a, SPELL_AURA_MOD_REGEN_DURING_COMBAT) {
                    add = regen_hp_per_spirit(p.class, spirit) * rates.health;
                    if !in_combat {
                        for x in a.holders.iter().flat_map(|h| h.auras.iter().flatten()) {
                            if x.aura_type == SPELL_AURA_MOD_HEALTH_REGEN_PERCENT {
                                add *= (100.0 + x.amount as f32) / 100.0;
                            }
                        }
                    } else {
                        add *= total(a, SPELL_AURA_MOD_REGEN_DURING_COMBAT) as f32 / 100.0;
                    }
                    if f.get(UNIT_FIELD_BYTES_1) & 0xFF != 0 {
                        add *= 1.5;
                    }
                    if !in_combat {
                        for x in a.holders.iter().flat_map(|h| h.auras.iter().flatten()) {
                            if x.aura_type == SPELL_AURA_MOD_REGEN && x.periodic > 0 {
                                add += x.amount as f32 * (REGEN_TIME_FULL as f32 / x.periodic as f32);
                            }
                        }
                    }
                }
                add += rates.health * 2.0 * (total(a, SPELL_AURA_MOD_HEALTH_REGEN_IN_COMBAT) as f32 / 5.0);
                add += p.regen.carry_health;
                p.regen.carry_health = add - (add as i32) as f32;
                if add > 0.0 {
                    f.set(UNIT_FIELD_HEALTH, (cur + add as u32).min(max));
                }
            }
            if !in_combat && !has_type(a, SPELL_AURA_INTERRUPT_REGEN) {
                let loss = 20.0 * rates.rage_loss * multiplier_misc(a, SPELL_AURA_MOD_POWER_REGEN_PERCENT, POWER_RAGE as i32);
                let cur = f.get(UNIT_FIELD_POWER1 + POWER_RAGE);
                f.set(UNIT_FIELD_POWER1 + POWER_RAGE, cur.saturating_sub(loss as u32));
            }
        }
        // Energy.
        let add = 20.0 * rates.energy * multiplier_misc(a, SPELL_AURA_MOD_POWER_REGEN_PERCENT, POWER_ENERGY as i32);
        let (cur, max) = (f.get(UNIT_FIELD_POWER1 + POWER_ENERGY), f.get(UNIT_FIELD_MAXPOWER1 + POWER_ENERGY));
        f.set(UNIT_FIELD_POWER1 + POWER_ENERGY, (cur + add as u32).min(max));
        // Mana (UpdateManaRegen folded in).
        let mut power_regen = regen_mp_per_spirit(p.class, spirit) * multiplier_misc(a, SPELL_AURA_MOD_POWER_REGEN_PERCENT, 0);
        let mut mp5 = total_misc(a, SPELL_AURA_MOD_POWER_REGEN, 0) as f32 / 5.0;
        // OnManaRegenCalculate of the scripted holders, in holder map (spell id) order.
        let water_shield = spells::water_shield_charges(|s| a.holders.iter().find(|h| h.spell == s).map(|h| h.charges));
        let mut scripted: Vec<_> =
            a.holders.iter().filter_map(|h| spell_store.get(h.spell).filter(|s| !s.script_name.is_empty()).map(|s| (s, h))).collect();
        scripted.sort_by_key(|(s, _)| s.id);
        for (s, h) in scripted {
            for x in h.auras.iter().flatten() {
                spells::on_mana_regen_calculate(s, x.eff, x.amount, water_shield, &mut power_regen, &mut mp5);
            }
        }
        let interrupt = total(a, SPELL_AURA_MOD_MANA_REGEN_INTERRUPT).min(100);
        let mut regen_interrupt = mp5 + power_regen * interrupt as f32 / 100.0;
        let mut regen = mp5 + power_regen;
        let gain = total(a, SPELL_AURA_MOD_MANA_GAIN_PERCENT);
        if gain != 0 {
            let m = ((100.0 + gain as f32) / 100.0).max(0.0);
            regen_interrupt *= m;
            regen *= m;
        }
        let per_tick = if p.regen.last_mana_use > 0 { regen_interrupt } else { regen };
        let add = per_tick * rates.mana * 2.0;
        let (cur, max) = (f.get(UNIT_FIELD_POWER1 + POWER_MANA), f.get(UNIT_FIELD_MAXPOWER1 + POWER_MANA));
        f.set(UNIT_FIELD_POWER1 + POWER_MANA, (cur + add as u32).min(max));
        // Energy regen time mod, the C++ placeholder formula.
        let mut time_mod = total(a, SPELL_AURA_MOD_ENERGY_REGEN_TIME);
        if time_mod > 0 {
            time_mod = (time_mod as f32 * f.get(UNIT_FIELD_STAT0 + 1) as f32 / 10.0) as i32;
        }
        p.regen.timer += (REGEN_TIME_FULL - time_mod).max(1);
    }

    /** @brief In combat: attacking something, or a living creature fights this player. */
    fn player_in_combat(&self, account: u32) -> bool {
        let Some(p) = self.sessions.get(&account).and_then(|s| s.player.as_ref()) else { return false };
        if p.combat.dead {
            return false;
        }
        if p.combat.target.is_some() {
            return true;
        }
        let guid = p.guid;
        self.creatures.active().into_iter().any(|i| {
            self.creatures.unit(i).is_some_and(|c| c.died_at.is_none() && c.fight.is_some_and(|f| f.target == guid))
        })
    }

    /** @brief CMSG_CANCEL_AURA (`HandleCancelAuraOpcode`): own positive, cancelable, non-passive auras. */
    pub(super) fn cancel_aura_handler(&mut self, account: u32, body: &[u8]) -> Vec<Packet> {
        let Some(spell) = body.get(..4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])) else { return Vec::new() };
        let game = &self.game;
        let Some(s) = game.spells.get(spell) else { return Vec::new() };
        if s.attributes & (SPELL_ATTR_CANT_CANCEL | SPELL_ATTR_HIDDEN_CLIENTSIDE | SPELL_ATTR_PASSIVE) != 0
            || (s.attributes_ex & SPELL_ATTR_EX_DONT_DISPLAY_IN_AURA_BAR != 0 && s.active_icon_id == 0)
        {
            return Vec::new();
        }
        let Some(p) = self.sessions.get_mut(&account).and_then(|x| x.player.as_mut()) else { return Vec::new() };
        let Some(h) = p.auras.holders.iter().find(|h| h.spell == spell) else { return Vec::new() };
        if !h.is_positive() {
            return Vec::new();
        }
        if h.caster != p.guid && s.effect.iter().any(|&e| tw_game::spell::is_area_aura_effect(e)) {
            return Vec::new();
        }
        let ad = tw_game::aura::AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        p.auras.remove_spell_by(&ad, spell, tw_game::aura::remove_mode::AURA_REMOVE_BY_CANCEL);
        tw_world::login_state::sync_auras(game, &mut p.auras, &mut p.stats, &mut p.fields);
        p.auras.packets.drain(..).map(|(o, b)| Packet::new(o, b)).collect()
    }
}
