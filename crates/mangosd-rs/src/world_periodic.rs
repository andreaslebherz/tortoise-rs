/*!
 * @brief Periodic auras in the world (`Aura::PeriodicTick`): one tick loop for players and creatures, the
 * periodic script hooks around each tick, triggered spells and dummy ticks.
 */

use tw_game::aura::{AuraData, PeriodicTick};
use tw_game::defines::attr::SPELL_ATTR_WEARER_CASTS_PROC_TRIGGER;
use tw_game::defines::aura::*;
use tw_game::proc_handler::{ProcAction, ProcUnit};
use tw_game::scripts::spells::{self, PeriodicHook};
use tw_proto::update_fields::unit::*;

use super::proc::{ProcSide, WorldView};
use super::*;

impl World {
    /** @brief `SpellAuraHolder::Update` of one unit: durations and periodic timers; returns the due ticks. */
    pub(super) fn update_side_auras(&mut self, side: ProcSide, dt: i32) -> Vec<PeriodicTick> {
        let game = &self.game;
        let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        let ua = match side {
            ProcSide::Player(a) => self.sessions.get_mut(&a).and_then(|s| s.player.as_mut()).map(|p| &mut p.auras),
            ProcSide::Creature(i) => self.creatures.unit_mut(i).and_then(|c| c.auras.as_mut()),
        };
        ua.map_or_else(Vec::new, |ua| ua.update(&ad, dt))
    }

    /** @brief Runs the ticks in order: `OnPeriodicTick`, the tick's effect by aura type, `OnPeriodicTickEnd`. */
    pub(super) fn run_periodic_ticks(&mut self, side: ProcSide, ticks: &[PeriodicTick], now: i64) {
        for t in ticks {
            // An earlier tick (a kill, a script) can have removed the holder.
            if !self.side_auras(side).is_some_and(|ua| ua.holders.iter().any(|h| h.serial == t.serial)) {
                continue;
            }
            self.periodic_hook(side, t, PeriodicHook::Tick);
            match (side, t.aura_type) {
                (ProcSide::Player(account), SPELL_AURA_PERIODIC_HEAL | SPELL_AURA_OBS_MOD_HEALTH | SPELL_AURA_PERIODIC_ENERGIZE) => {
                    self.player_periodic_restore(account, t)
                }
                (ProcSide::Player(account), SPELL_AURA_MOD_POWER_REGEN) => self.player_power_regen_tick(account, t),
                (ProcSide::Player(account), SPELL_AURA_PERIODIC_MANA_LEECH) => self.player_power_leech(account, t),
                (ProcSide::Creature(i), SPELL_AURA_PERIODIC_DAMAGE) => self.periodic_damage(i, t, now),
                (ProcSide::Player(account), SPELL_AURA_PERIODIC_DAMAGE | SPELL_AURA_PERIODIC_DAMAGE_PERCENT) => {
                    self.player_periodic_damage(account, t)
                }
                (_, SPELL_AURA_PERIODIC_TRIGGER_SPELL | SPELL_AURA_PERIODIC_TRIGGER_SPELL2) => self.periodic_trigger(side, t),
                (_, SPELL_AURA_DUMMY) => self.periodic_hook(side, t, PeriodicHook::Dummy),
                // MOD_REGEN only plays the eating emote; the health comes from the regen tick.
                (_, SPELL_AURA_MOD_REGEN) => {}
                // Other types tick only through a script's SetPeriodicTimer; C++ runs nothing for them.
                (_, SPELL_AURA_PERIODIC_HEAL | SPELL_AURA_OBS_MOD_HEALTH | SPELL_AURA_OBS_MOD_MANA
                | SPELL_AURA_PERIODIC_ENERGIZE | SPELL_AURA_PERIODIC_LEECH | SPELL_AURA_PERIODIC_HEALTH_FUNNEL
                | SPELL_AURA_PERIODIC_MANA_FUNNEL | SPELL_AURA_PERIODIC_MANA_LEECH | SPELL_AURA_MOD_POWER_REGEN
                | SPELL_AURA_PERIODIC_DAMAGE_PERCENT | SPELL_AURA_POWER_BURN_MANA) => {
                    self.report_proc(t.spell, "periodic tick of this aura type on this unit is not ported yet")
                }
                _ => {}
            }
            self.periodic_hook(side, t, PeriodicHook::TickEnd);
        }
    }

    /**
     * @brief `PeriodicTick` PERIODIC_DAMAGE(_PERCENT) of a creature's aura on a player: amount, the periodic
     * amount hooks, damage taken, absorb and resist, log, deal, `OnPeriodicDamageAfterDeal`. A caster that left
     * the world deals nothing; a player caster (PvP) is not ported. Weapon-class DoTs use the white-swing
     * `MeleeDamageBonusTaken`; damage procs of the tick are not run yet.
     */
    fn player_periodic_damage(&mut self, account: u32, t: &PeriodicTick) {
        use tw_game::melee;
        use tw_game::spell_damage as sd;
        let Some(s) = self.game.spells.get(t.spell).cloned() else { return };
        let Some(index) = self.creatures.index_of(t.caster) else { return };
        let Some(p) = self.player(account) else { return };
        if p.combat.dead {
            return;
        }
        let game = &self.game;
        let v = Self::player_combatant(game, p);
        let Some(a) = self.creature_combatant(index, v.level) else { return };
        let mask = sd::school_mask(&s);
        if s.attributes & tw_game::defines::attr::SPELL_ATTR_UNAFFECTED_BY_INVULNERABILITY == 0 && v.immune_school_mask & mask != 0 {
            return;
        }
        let amount = t.amount.max(0) as u32;
        let mut pdamage = if t.aura_type == SPELL_AURA_PERIODIC_DAMAGE {
            amount
        } else {
            p.fields.get(UNIT_FIELD_MAXHEALTH).wrapping_mul(amount) / 100
        };
        let side = ProcSide::Player(account);
        let hook = self.tick_hook(side, t);
        if let Some(h) = &hook {
            let mut f = pdamage as f32;
            let view = WorldView { w: self, owner: side, other: None };
            spells::on_periodic_calculate_amount(&h.hook(), &view, &mut f);
            pdamage = (f.max(0.0) + self.rng.frand(0.0, 1.0)).floor() as u32;
        }
        if let Some(h) = &hook {
            let mut f = pdamage as f32;
            let view = WorldView { w: self, owner: side, other: None };
            spells::on_periodic_damage_calculate_amount(&h.hook(), &view, &self.game.maps, &mut f);
            pdamage = (f.max(0.0) + self.rng.frand(0.0, 1.0)).floor() as u32;
        }
        let game = &self.game;
        let Some(p) = self.sessions.get_mut(&account).and_then(|x| x.player.as_mut()) else { return };
        let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        pdamage = if s.dmg_class <= sd::SPELL_DAMAGE_CLASS_MAGIC {
            let auras = &p.auras;
            let spell_mod = |op: u32, val: &mut f32| auras.apply_spell_mod_f32(&ad, &s, op, val);
            let xv = sd::CasterExtra { class: p.class, spell_mod: &spell_mod };
            sd::bonus_taken(Some(&xv), &v, &s, Self::spell_timing(game, &s), t.eff, pdamage, false, true)
        } else {
            melee::bonus_taken(&v, &a, pdamage, 0)
        };
        // CalculateDamageAbsorbAndResist: resist first (DOT: a tenth of the chance), then the shields.
        let mut resist = 0i32;
        let can_resist = mask & 1 == 0 && !s.is_binary && s.attributes_ex4 & tw_game::defines::attr_ex4::SPELL_ATTR_EX4_IGNORE_RESISTANCES == 0;
        let chance = melee::spell_resist_chance(&a, &v, mask, true);
        if pdamage > 0 && (can_resist || chance < 0.0) {
            let chance = if chance < 0.0 { chance } else { chance * 0.1 };
            resist = (pdamage as i64 as f32 * melee::roll_resist_multiplier(chance, &mut self.rng)) as i32;
        }
        let after_resist = if resist > 0 { pdamage.saturating_sub(resist as u32) } else { pdamage };
        let absorb = p.auras.absorb_damage(&ad, mask, after_resist as i32);
        let mut d = pdamage.wrapping_add(if resist < 0 { resist.unsigned_abs() } else { 0 });
        let malus = absorb.wrapping_add(resist.max(0) as u32);
        d = d.saturating_sub(malus);
        if absorb > 0 {
            tw_world::login_state::sync_auras(game, &mut p.auras, &mut p.stats, &mut p.fields);
        }
        let shield_packets: Vec<Packet> = p.auras.packets.drain(..).map(|(o, b)| Packet::new(o, b)).collect();
        let me = p.guid;
        let health = p.fields.get(UNIT_FIELD_HEALTH).saturating_sub(d);
        p.fields.set(UNIT_FIELD_HEALTH, health);
        if let Some(x) = self.sessions.get_mut(&account) {
            x.outbox.extend(shield_packets);
        }
        let log = Packet::new(
            op::SMSG_PERIODICAURALOG,
            sd::periodic_damage_log(me, t.caster, t.spell, t.aura_type, d, s.school, absorb, resist),
        );
        self.send_to_viewers(me, &log);
        if health == 0 {
            if let Some(p) = self.player_mut(account)
                && let Some(target) = p.combat.target.take()
            {
                let g = p.guid;
                self.send_to_viewers(g, &super::combat::attack_stop(g, target));
            }
            self.kill_player(account);
            if self.creatures.unit(index).is_some_and(|c| c.died_at.is_none() && c.fight.is_some()) {
                self.evade(index);
            }
            return;
        }
        if let Some(h) = &hook {
            let mut actions = Vec::new();
            {
                let mut rng = std::mem::replace(&mut self.rng, tw_common::rng::MtRand::from_seed(0));
                let view = WorldView { w: self, owner: side, other: None };
                spells::on_periodic_damage_after_deal(&h.hook(), &view, &mut rng, &mut actions);
                self.rng = rng;
            }
            for x in &actions {
                self.apply_proc_action(side, None, x);
            }
        }
    }

    /** @brief The script hook view of the tick's aura (None: no script or the holder is gone). */
    pub(super) fn tick_hook(&self, side: ProcSide, t: &PeriodicTick) -> Option<TickHook> {
        let spell = self.game.spells.get(t.spell)?;
        if spell.script_name.is_empty() {
            return None;
        }
        let h = self.side_auras(side)?.holders.iter().find(|h| h.serial == t.serial)?;
        let a = h.auras[t.eff].as_ref()?;
        Some(TickHook {
            spell: spell.clone(),
            eff: t.eff,
            caster: h.caster,
            stack: h.stack,
            duration: h.duration,
            aura_type: a.aura_type,
            amount: a.amount,
            misc: a.misc,
            period: a.periodic,
            script_state: h.script_state,
            tick: a.periodic_tick,
        })
    }

    /** @brief A periodic script hook of the tick's aura; its intents are applied at once. */
    fn periodic_hook(&mut self, side: ProcSide, t: &PeriodicTick, kind: PeriodicHook) {
        let Some(h) = self.tick_hook(side, t) else { return };
        let hk = h.hook();
        let mut actions = Vec::new();
        spells::on_periodic(kind, &hk, &WorldView { w: self, owner: side, other: None }, &mut actions);
        if super::proc::trace_procs() && !actions.is_empty() {
            eprintln!("periodic {kind:?} spell {} eff {} tick {} -> {actions:?}", t.spell, t.eff, t.tick);
        }
        for x in &actions {
            self.apply_proc_action(side, None, x);
        }
    }

    /** @brief Periodic heal, percent heal and energize on a player, with the periodic log. */
    fn player_periodic_restore(&mut self, account: u32, t: &PeriodicTick) {
        let Some(p) = self.player_mut(account) else { return };
        if p.combat.dead {
            return;
        }
        let amount = t.amount.max(0) as u32;
        let guid = p.guid;
        let mut body = Vec::new();
        tw_game::spell_damage::pack_guid(&mut body, guid);
        tw_game::spell_damage::pack_guid(&mut body, t.caster);
        body.extend_from_slice(&t.spell.to_le_bytes());
        body.extend_from_slice(&1u32.to_le_bytes());
        body.extend_from_slice(&t.aura_type.to_le_bytes());
        if t.aura_type == SPELL_AURA_PERIODIC_ENERGIZE {
            let misc = t.misc;
            if !(0..5).contains(&misc) || p.fields.get(UNIT_FIELD_MAXPOWER1 + misc as u16) == 0 {
                return;
            }
            let i = UNIT_FIELD_POWER1 + misc as u16;
            let max = p.fields.get(UNIT_FIELD_MAXPOWER1 + misc as u16);
            p.fields.set(i, (p.fields.get(i) + amount).min(max));
            body.extend_from_slice(&(misc as u32).to_le_bytes());
            body.extend_from_slice(&amount.to_le_bytes());
        } else {
            let max = p.fields.get(UNIT_FIELD_MAXHEALTH);
            let heal = if t.aura_type == SPELL_AURA_OBS_MOD_HEALTH { max * amount / 100 } else { amount };
            p.fields.set(UNIT_FIELD_HEALTH, (p.fields.get(UNIT_FIELD_HEALTH) + heal).min(max));
            body.extend_from_slice(&heal.to_le_bytes());
        }
        self.send_to_viewers(guid, &Packet::new(op::SMSG_PERIODICAURALOG, body));
    }

    /**
     * @brief `PERIODIC_MANA_LEECH` on a player: the power of the aura's misc value drains by the amount (after
     * `OnPeriodicCalculateAmount`, dithered), the caster gains it times the effect's multiplier. Creature casters
     * gain nothing yet (no creature power), and there is no threat or damage-interrupt yet.
     */
    fn player_power_leech(&mut self, account: u32, t: &PeriodicTick) {
        let Some(s) = self.game.spells.get(t.spell).cloned() else { return };
        let Some(p) = self.player(account) else { return };
        let power_type = p.fields.get(UNIT_FIELD_BYTES_0) >> 24 & 0xff;
        if p.combat.dead || !(0..5).contains(&t.misc) || power_type as i32 != t.misc {
            return;
        }
        let guid = p.guid;
        let caster = if t.caster == guid { Some(ProcSide::Player(account)) } else { self.side_of(t.caster) };
        let caster_alive = match caster {
            Some(ProcSide::Player(a)) => self.player(a).is_some_and(|c| !c.combat.dead),
            Some(ProcSide::Creature(i)) => self.creatures.unit(i).is_some_and(|c| c.died_at.is_none()),
            None => false,
        };
        if !caster_alive {
            return;
        }
        let mut amount = t.amount.max(0) as f32;
        if let Some(h) = self.tick_hook(ProcSide::Player(account), t) {
            spells::on_periodic_calculate_amount(&h.hook(), &WorldView { w: self, owner: ProcSide::Player(account), other: None }, &mut amount);
        }
        // dither(): floor(v + frand(0, 1)).
        let pdamage = (amount.max(0.0) + self.rng.frand(0.0, 1.0)).floor() as u32;
        let game = &self.game;
        let Some(p) = self.sessions.get_mut(&account).and_then(|s| s.player.as_mut()) else { return };
        let i = UNIT_FIELD_POWER1 + t.misc as u16;
        let drain = p.fields.get(i).min(pdamage);
        p.fields.set(i, p.fields.get(i) - drain);
        let mut multiplier = 0.0f32;
        let caster_max = match caster {
            Some(ProcSide::Player(a)) if a == account => p.fields.get(UNIT_FIELD_MAXPOWER1 + t.misc as u16),
            _ => 0,
        };
        if caster_max > 0 {
            multiplier = s.effect_multiple_value[t.eff];
            let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
            p.auras.apply_spell_mod_f32(&ad, &s, tw_game::defines::spellmod::SPELLMOD_MULTIPLE_VALUE, &mut multiplier);
        }
        let mut body = Vec::new();
        tw_game::spell_damage::pack_guid(&mut body, guid);
        tw_game::spell_damage::pack_guid(&mut body, t.caster);
        body.extend_from_slice(&t.spell.to_le_bytes());
        body.extend_from_slice(&1u32.to_le_bytes());
        body.extend_from_slice(&t.aura_type.to_le_bytes());
        body.extend_from_slice(&(t.misc as u32).to_le_bytes());
        body.extend_from_slice(&drain.to_le_bytes());
        body.extend_from_slice(&multiplier.to_le_bytes());
        let gain = (drain as f32 * multiplier) as i32;
        if gain != 0 && caster == Some(ProcSide::Player(account)) {
            let max = p.fields.get(UNIT_FIELD_MAXPOWER1 + t.misc as u16) as i32;
            p.fields.set(i, (p.fields.get(i) as i32 + gain).clamp(0, max) as u32);
        }
        self.send_to_viewers(guid, &Packet::new(op::SMSG_PERIODICAURALOG, body));
    }

    /** @brief `MOD_POWER_REGEN` tick: only rage gains per tick (Anger Management); mana comes from the regen. */
    fn player_power_regen_tick(&mut self, account: u32, t: &PeriodicTick) {
        let Some(p) = self.player_mut(account) else { return };
        let power_type = p.fields.get(UNIT_FIELD_BYTES_0) >> 24 & 0xff;
        if p.combat.dead || power_type as i32 != t.misc || power_type != 1 {
            return;
        }
        let i = UNIT_FIELD_POWER1 + 1;
        let max = p.fields.get(UNIT_FIELD_MAXPOWER1 + 1);
        let v = (p.fields.get(i) as i32 + t.amount * 3 / 5).clamp(0, max as i32);
        p.fields.set(i, v as u32);
    }

    /**
     * @brief `Aura::TriggerSpell`, generic part: the wearer or the caster casts the effect's trigger spell; outside
     * channels the aura's owner casts it on itself. The custom cases for spells without a trigger spell are
     * creature and boss spells (S9).
     */
    fn periodic_trigger(&mut self, side: ProcSide, t: &PeriodicTick) {
        let Some(s) = self.game.spells.get(t.spell).cloned() else { return };
        let owner_guid = self.side_guid(side);
        let caster_guid = if s.attributes & SPELL_ATTR_WEARER_CASTS_PROC_TRIGGER != 0 { owner_guid } else { t.caster };
        if caster_guid == 0 {
            return;
        }
        let trigger = s.effect_trigger_spell[t.eff];
        if self.game.spells.get(trigger).is_none() && s.script_name.is_empty() {
            self.report_proc(t.spell, "periodic trigger without a trigger spell: custom case (S9)");
            return;
        }
        match t.spell {
            // Goblin and Gnomish Rocket Boots: one in 100 ticks explodes.
            8892 | 13141 if self.rng.urand(0, 99) != 0 => return,
            _ => {}
        }
        // Outside channels the owner casts on itself; a channel's aura on its target is cast by the channeler.
        let mut caster = ProcUnit::Owner;
        if tw_game::spell_damage::is_channeled(&s) && s.effect[t.eff] != tw_game::defines::effect::SPELL_EFFECT_PERSISTENT_AREA_AURA {
            if owner_guid == caster_guid {
                // Channel object targets are not tracked yet.
                self.report_proc(t.spell, "periodic trigger of a channel at its caster needs the channel target");
                return;
            }
            caster = ProcUnit::Unit(t.caster);
        }
        // OnPeriodicTrigger may cast on its own and clear the spell.
        if let Some(h) = self.tick_hook(side, t) {
            let mut actions = Vec::new();
            let keep = spells::on_periodic_trigger(&h.hook(), &WorldView { w: self, owner: side, other: None }, &mut actions);
            if super::proc::trace_procs() {
                eprintln!("periodic Trigger spell {} eff {} tick {} keep {keep} -> {actions:?}", t.spell, t.eff, t.tick);
            }
            for x in &actions {
                self.apply_proc_action(side, None, x);
            }
            if !keep || self.game.spells.get(trigger).is_none() {
                return;
            }
        }
        self.apply_proc_action(side, None, &ProcAction::Cast { caster, target: ProcUnit::Owner, spell: trigger, by_spell: t.spell, cast_item: 0 });
    }
}

/** @brief An owned copy of what a periodic hook reads, so the world can be borrowed again around the hook. */
pub(super) struct TickHook {
    spell: tw_game::spell::SpellEntry,
    eff: usize,
    caster: u64,
    stack: u32,
    duration: i32,
    aura_type: u32,
    amount: i32,
    misc: i32,
    period: i32,
    script_state: u64,
    tick: u32,
}

impl TickHook {
    /** @brief The hook argument. */
    pub(super) fn hook(&self) -> spells::AuraHook<'_> {
        spells::AuraHook {
            spell: &self.spell,
            eff: self.eff,
            apply: true,
            remove_mode: 0,
            caster: self.caster,
            stack: self.stack,
            duration: self.duration,
            aura_type: self.aura_type,
            amount: self.amount,
            misc: self.misc,
            period: self.period,
            script_state: self.script_state,
            tick: self.tick,
            initial_absorb: 0,
        }
    }
}
