/*!
 * @brief Channeled spells of players (`Spell` in SPELL_STATE_CASTING): `SendChannelStart`, the per-tick checks of
 * `Spell::update`, the normal end with the delayed field reset (`ChannelResetEvent`) and `Spell::cancel`
 * (target auras removed, MSG_CHANNEL_UPDATE 0, interrupt packet).
 * Not yet: pushback on damage (`DelayedChannel`), persistent area aura channels, game object channel targets,
 * the self-root exception of the movement check.
 */

use tw_game::aura::AuraData;
use tw_proto::update_fields::unit::*;

use super::proc::ProcSide;
use super::*;

/** @brief `AURA_INTERRUPT_FLAG_MOVE`. */
const AURA_INTERRUPT_FLAG_MOVE: u32 = 0x08;
/** @brief `CHANNEL_FLAG_TURNING`. */
const CHANNEL_FLAG_TURNING: u32 = 0x10;
/** @brief `SPELL_ATTR_EX3_HIDE_CHANNEL_BAR`. */
const SPELL_ATTR_EX3_HIDE_CHANNEL_BAR: u32 = 0x2000;
/** @brief `SPELL_INTERRUPT_FLAG_DAMAGE`: the cast loses time on damage. */
const SPELL_INTERRUPT_FLAG_DAMAGE: u32 = 0x02;
/** @brief `SPELL_INTERRUPT_FLAG_ABORT_ON_DMG`. */
const SPELL_INTERRUPT_FLAG_ABORT_ON_DMG: u32 = 0x10;
/** @brief `CHANNEL_FLAG_DAMAGE`. */
const CHANNEL_FLAG_DAMAGE: u32 = 0x0002;
/** @brief `CHANNEL_FLAG_DAMAGE2`. */
const CHANNEL_FLAG_DAMAGE2: u32 = 0x0080;
/** @brief `CHANNEL_FLAG_DELAY`. */
const CHANNEL_FLAG_DELAY: u32 = 0x4000;
/** @brief `MOVEFLAG_JUMPING`. */
const MOVEFLAG_JUMPING: u32 = 0x2000;
/** @brief `SPELL_INTERRUPT_FLAG_MOVEMENT`. */
const SPELL_INTERRUPT_FLAG_MOVEMENT: u32 = 0x01;
/** @brief `TARGET_UNIT_CASTER`. */
const TARGET_UNIT_CASTER: u32 = 1;
/** @brief The `ChannelResetEvent` delay: the fields stay so the last tick's visual plays. */
const CHANNEL_RESET_MS: u64 = 1000;

/** @brief A channel in progress (`CURRENT_CHANNELED_SPELL` in SPELL_STATE_CASTING). */
#[derive(Clone, Debug)]
pub struct Channel {
    pub spell: u32,
    /** @brief Remaining channel time in ms. */
    pub timer: i32,
    /** @brief Position and orientation at the cast (movement and turning checks). */
    pub start: [f32; 4],
    /** @brief Units the spell hit (`m_UniqueTargetInfo` without misses). */
    pub targets: Vec<u64>,
    /** @brief `m_delayAtDamageCount`. */
    pub delay_count: u8,
}

/** @brief MSG_CHANNEL_UPDATE with the remaining time. */
fn channel_update(time: u32) -> Packet {
    Packet::new(op::MSG_CHANNEL_UPDATE, time.to_le_bytes().to_vec())
}

impl World {
    /** @brief `handle_immediate` for a channeled spell: duration with mods, SendChannelStart, channel fields. */
    pub(super) fn start_channel(&mut self, account: u32, s: &tw_game::spell::SpellEntry, targets: Vec<u64>) {
        let game = &self.game;
        let Some(p) = self.sessions.get_mut(&account).and_then(|x| x.player.as_mut()) else { return };
        let mut duration = game.rules.duration(s);
        if duration != -1 {
            let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
            p.auras.apply_spell_mod_i32(&ad, s, tw_game::defines::spellmod::SPELLMOD_DURATION, &mut duration);
        }
        if duration == 0 {
            return;
        }
        let duration = if duration < 0 { u32::MAX } else { duration as u32 };
        let guid = p.guid;
        // The first hit target other than the caster is the channel object.
        let object = targets.iter().copied().find(|&t| t != guid).unwrap_or(0);
        p.fields.set(UNIT_FIELD_CHANNEL_OBJECT, object as u32);
        p.fields.set(UNIT_FIELD_CHANNEL_OBJECT + 1, (object >> 32) as u32);
        p.fields.set(UNIT_CHANNEL_SPELL, s.id);
        p.casting.channel = Some(Channel { spell: s.id, timer: duration.min(i32::MAX as u32) as i32, start: p.movement.pos, targets, delay_count: 0 });
        p.casting.channel_reset = None;
        let mut b = s.id.to_le_bytes().to_vec();
        b.extend_from_slice(&duration.to_le_bytes());
        if let Some(session) = self.sessions.get_mut(&account) {
            session.outbox.push(Packet::new(op::MSG_CHANNEL_START, b));
        }
    }

    /** @brief `Spell::update` of a player's channel: movement, jump, turning, incapacitation, targets, timer. */
    pub(super) fn update_channel(&mut self, account: u32, dt: i32) {
        let ms = u64::from(self.world_ms());
        let Some(p) = self.player_mut(account) else { return };
        if p.casting.channel.is_none()
            && let Some(at) = p.casting.channel_reset
            && ms >= at
        {
            p.casting.channel_reset = None;
            clear_channel_fields(p);
        }
        let Some(ch) = p.casting.channel.clone() else { return };
        let Some(s) = self.game.spells.get(ch.spell).cloned() else { return };
        let p = self.player_mut(account).expect("player");
        let (pos, flags, dead) = (p.movement.pos, p.movement.flags, p.combat.dead);
        let moved = (ch.start[0] - pos[0]).abs() > 0.5 || (ch.start[1] - pos[1]).abs() > 0.5 || (ch.start[2] - pos[2]).abs() > 0.5;
        let move_breaks = s.interrupt_flags & SPELL_INTERRUPT_FLAG_MOVEMENT != 0
            || s.aura_interrupt_flags & AURA_INTERRUPT_FLAG_MOVE != 0
            || s.channel_interrupt_flags & AURA_INTERRUPT_FLAG_MOVE != 0;
        if dead || (ch.timer != 0 && s.attributes_ex3 & SPELL_ATTR_EX3_HIDE_CHANNEL_BAR == 0 && moved && move_breaks) {
            self.cancel_channel(account);
            return;
        }
        let mut timer = ch.timer;
        if timer > 0 {
            let incapacitated = !matches!(ch.spell, 24322 | 24323) && self.player_cannot_react(account);
            let jumped = !matches!(ch.spell, 24322 | 24323) && flags & MOVEFLAG_JUMPING != 0;
            let turned = s.channel_interrupt_flags & CHANNEL_FLAG_TURNING != 0 && ch.start[3] != pos[3];
            if incapacitated || jumped || turned {
                self.cancel_channel(account);
                return;
            }
            if !self.channel_has_valid_target(account, &s, &ch.targets) {
                self.end_channel(account);
                return;
            }
            timer -= dt.min(timer);
        }
        if timer == 0 {
            self.end_channel(account);
            return;
        }
        if let Some(c) = self.player_mut(account).and_then(|p| p.casting.channel.as_mut()) {
            c.timer = timer;
        }
    }

    /** @brief `UNIT_STAT_CAN_NOT_REACT` of a player: stunned, feigning death, confused or fleeing. */
    fn player_cannot_react(&self, account: u32) -> bool {
        use tw_game::defines::aura::{SPELL_AURA_FEIGN_DEATH, SPELL_AURA_MOD_CONFUSE, SPELL_AURA_MOD_FEAR, SPELL_AURA_MOD_STUN};
        self.player(account).is_some_and(|p| {
            p.auras
                .holders
                .iter()
                .flat_map(|h| h.auras.iter().flatten())
                .any(|a| matches!(a.aura_type, SPELL_AURA_MOD_STUN | SPELL_AURA_FEIGN_DEATH | SPELL_AURA_MOD_FEAR | SPELL_AURA_MOD_CONFUSE))
        })
    }

    /** @brief `HasValidUnitPresentInTargetList`: a channel without aura targets lasts while the caster lives;
     * otherwise one hit target must still be alive. */
    fn channel_has_valid_target(&self, account: u32, s: &tw_game::spell::SpellEntry, targets: &[u64]) -> bool {
        let needs_targets = (0..3).any(|i| {
            s.effect[i] == tw_game::defines::effect::SPELL_EFFECT_APPLY_AURA
                && s.effect_apply_aura_name[i] != 0
                && s.effect_implicit_target_a[i] != TARGET_UNIT_CASTER
        });
        if !needs_targets {
            return self.player(account).is_some_and(|p| !p.combat.dead);
        }
        targets.iter().any(|&t| match self.side_of(t) {
            Some(ProcSide::Creature(i)) => self.creatures.unit(i).is_some_and(|c| c.died_at.is_none()),
            Some(ProcSide::Player(a)) => self.player(a).is_some_and(|p| !p.combat.dead),
            None => false,
        })
    }

    /** @brief `SendChannelUpdate(0)` at the normal end: the client's bar runs out by itself, the fields are reset
     * a second later. */
    fn end_channel(&mut self, account: u32) {
        let ms = u64::from(self.world_ms());
        if let Some(p) = self.player_mut(account) {
            p.casting.channel = None;
            p.casting.channel_reset = Some(ms + CHANNEL_RESET_MS);
        }
    }

    /** @brief `Spell::cancel` of a channel: the spell's auras leave its living targets, the fields are reset at once,
     * MSG_CHANNEL_UPDATE 0 to the caster and the interrupt to the viewers. */
    pub(super) fn cancel_channel(&mut self, account: u32) {
        let Some(p) = self.player_mut(account) else { return };
        let Some(ch) = p.casting.channel.take() else { return };
        p.casting.channel_reset = None;
        let guid = p.guid;
        clear_channel_fields(p);
        for &t in &ch.targets {
            let Some(side) = self.side_of(t) else { continue };
            let alive = match side {
                ProcSide::Creature(i) => self.creatures.unit(i).is_some_and(|c| c.died_at.is_none()),
                ProcSide::Player(a) => self.player(a).is_some_and(|p| !p.combat.dead),
            };
            if alive {
                self.with_auras(side, |ua, ad| ua.remove_spell_by_caster(ad, ch.spell, guid));
                self.sync_side_auras(side);
            }
        }
        if let Some(session) = self.sessions.get_mut(&account) {
            session.outbox.push(channel_update(0));
        }
        self.send_to_viewers(guid, &super::cast::interrupted(guid, ch.spell));
    }

    /**
     * @brief The pushback part of `Unit::DealDamage` for a player hit by `attacker` (not a DoT): a preparing cast is
     * aborted or delayed (`Spell::Delayed`), a channel shortened (`DelayedChannel`) or broken.
     */
    pub(super) fn pushback_on_damage(&mut self, account: u32, attacker: u64) {
        let Some(p) = self.player(account) else { return };
        let guid = p.guid;
        if let Some(c) = p.casting.current.clone()
            && let Some(s) = self.game.spells.get(c.spell).cloned()
        {
            if s.interrupt_flags & SPELL_INTERRUPT_FLAG_ABORT_ON_DMG != 0 {
                let out = self.cancel_cast(account);
                if let Some(session) = self.sessions.get_mut(&account) {
                    session.outbox.extend(out);
                }
            } else if s.interrupt_flags & SPELL_INTERRUPT_FLAG_DAMAGE != 0 && !self.pushback_resisted(account, &s) {
                let p = self.player_mut(account).expect("player");
                let cur = p.casting.current.as_mut().expect("cast");
                let mut delay = next_delay(&mut cur.delay_count);
                if cur.timer + delay > cur.cast_time {
                    delay = cur.cast_time - cur.timer;
                    cur.timer = cur.cast_time;
                } else {
                    cur.timer += delay;
                }
                let mut b = guid.to_le_bytes().to_vec();
                b.extend_from_slice(&(delay as u32).to_le_bytes());
                if let Some(session) = self.sessions.get_mut(&account) {
                    session.outbox.push(Packet::new(op::SMSG_SPELL_DELAYED, b));
                }
            }
        }
        let Some(ch) = self.player(account).and_then(|p| p.casting.channel.clone()) else { return };
        let Some(s) = self.game.spells.get(ch.spell).cloned() else { return };
        if s.channel_interrupt_flags & CHANNEL_FLAG_DELAY != 0 {
            // Own damage does not shorten a channel.
            if attacker != guid {
                self.delayed_channel(account, &s);
            }
        } else if s.channel_interrupt_flags & (CHANNEL_FLAG_DAMAGE | CHANNEL_FLAG_DAMAGE2) != 0 {
            self.cancel_channel(account);
        }
    }

    /** @brief `Spell::DelayedChannel`: the channel and its auras on the hit targets lose time. */
    fn delayed_channel(&mut self, account: u32, s: &tw_game::spell::SpellEntry) {
        if self.pushback_resisted(account, s) {
            return;
        }
        let p = self.player_mut(account).expect("player");
        let guid = p.guid;
        let Some(ch) = p.casting.channel.as_mut() else { return };
        let mut delay = next_delay(&mut ch.delay_count);
        if ch.timer < delay {
            delay = ch.timer;
            ch.timer = 0;
        } else {
            ch.timer -= delay;
        }
        let (timer, targets) = (ch.timer, ch.targets.clone());
        for t in targets {
            let Some(side) = self.side_of(t) else { continue };
            self.with_auras(side, |ua, _| ua.delay_holder(s.id, delay, guid));
            self.sync_side_auras(side);
        }
        // SendChannelUpdate: 0 goes the normal-end way when the update loop sees the empty timer.
        if timer != 0
            && let Some(session) = self.sessions.get_mut(&account)
        {
            session.outbox.push(channel_update(timer as u32));
        }
    }

    /** @brief The resist roll of pushback: SPELLMOD_NOT_LOSE_CASTING_TIME on 100, plus SPELL_AURA_RESIST_PUSHBACK. */
    fn pushback_resisted(&mut self, account: u32, s: &tw_game::spell::SpellEntry) -> bool {
        let game = &self.game;
        let Some(p) = self.sessions.get(&account).and_then(|x| x.player.as_ref()) else { return true };
        let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        let mut resist = 100;
        p.auras.apply_spell_mod_i32(&ad, s, tw_game::defines::spellmod::SPELLMOD_NOT_LOSE_CASTING_TIME, &mut resist);
        let aura: i32 = p
            .auras
            .holders
            .iter()
            .flat_map(|h| h.auras.iter().flatten())
            .filter(|a| a.aura_type == tw_game::defines::aura::SPELL_AURA_RESIST_PUSHBACK)
            .map(|a| a.amount)
            .sum();
        resist += aura - 100;
        // roll_chance_i: chance > irand(0, 99).
        resist > self.rng.irand(0, 99)
    }

    /** @brief CMSG_CANCEL_CHANNELLING: the player stops the channel. */
    pub(super) fn cancel_channelling_handler(&mut self, account: u32) -> Vec<Packet> {
        self.cancel_channel(account);
        Vec::new()
    }
}

/** @brief `GetNextDelayAtDamageMsTime`: 1000, 800, ... 200 ms. */
fn next_delay(count: &mut u8) -> i32 {
    if *count < 5 {
        let d = 1000 - i32::from(*count) * 200;
        *count += 1;
        d
    } else {
        200
    }
}

/** @brief Channel object and channel spell back to none. */
fn clear_channel_fields(p: &mut InWorld) {
    p.fields.set(UNIT_FIELD_CHANNEL_OBJECT, 0);
    p.fields.set(UNIT_FIELD_CHANNEL_OBJECT + 1, 0);
    p.fields.set(UNIT_CHANNEL_SPELL, 0);
}
