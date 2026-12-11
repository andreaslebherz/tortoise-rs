/*!
 * @brief Creature assistance: `Creature::CallAssistance` at AttackStart (same-faction neighbours join after
 * `CreatureFamilyAssistanceDelay`, `AssistDelayEvent`) and `CallForHelp` every second while a fighter is more
 * than 10 yards from its spawn point. Not yet: linked leash timers of assistants, creature-vs-creature
 * victims, invisibility.
 */

use tw_proto::update_fields::unit::*;

use super::combat::{f32_field, los, terrain_around};
use super::*;

/** @brief `CREATURE_FLAG_EXTRA_NO_AGGRO`, `CREATURE_FLAG_EXTRA_NO_ASSIST`. */
const NO_AGGRO_OR_ASSIST: u32 = 0x2 | 0x0001_0000;
/** @brief UNIT_FLAG_SPAWNING, UNIT_FLAG_NOT_SELECTABLE, UNIT_FLAG_IMMUNE_TO_NPC. */
const NOT_ASSISTING_FLAGS: u32 = 0x2 | 0x0200_0000 | 0x200;
/** @brief UNIT_FLAG_IN_COMBAT. */
const IN_COMBAT: u32 = 0x0008_0000;
/** @brief `m_callForHelpTimer` period. */
const CALL_FOR_HELP_MS: i32 = 1000;

/** @brief `AssistDelayEvent`: who called, on whom, and the creatures that heard it (search order). */
#[derive(Clone, Debug)]
pub struct AssistEvent {
    pub due_ms: u64,
    pub owner: usize,
    pub victim: u64,
    pub assistants: Vec<usize>,
}

/** @brief `CreatureFamilyAssistanceRadius` and `CreatureFamilyAssistanceDelay`. */
#[derive(Clone, Copy, Debug)]
pub struct AssistConfig {
    pub radius: f32,
    pub delay_ms: u32,
}

impl Default for AssistConfig {
    fn default() -> Self {
        Self { radius: 10.0, delay_ms: 1500 }
    }
}

impl World {
    /** @brief `Creature::CanAssistTo(u, enemy, checkfaction)` for a player enemy. */
    fn can_assist_to(&self, index: usize, owner: usize, enemy_faction: u32, check_faction: bool) -> bool {
        let Some(c) = self.creatures.unit(index) else { return false };
        if c.died_at.is_some() {
            return false;
        }
        if self.creatures.data().template(c.entry).is_none_or(|t| t.flags_extra & NO_AGGRO_OR_ASSIST != 0) {
            return false;
        }
        let flags = c.fields.get(UNIT_FIELD_FLAGS);
        if flags & NOT_ASSISTING_FLAGS != 0 {
            return false;
        }
        if c.fight.is_some() || flags & IN_COMBAT != 0 {
            return false;
        }
        // IsInEvadeMode: running home.
        if c.motion.as_ref().is_some_and(|m| m.facing.is_some()) {
            return false;
        }
        let Some(o) = self.creatures.unit(owner) else { return false };
        let (mine, theirs) = (c.fields.get(UNIT_FIELD_FACTIONTEMPLATE), o.fields.get(UNIT_FIELD_FACTIONTEMPLATE));
        if check_faction && mine != theirs || !check_faction && !self.factions_friendly(mine, theirs) {
            return false;
        }
        self.factions_hostile(mine, enemy_faction)
    }

    /** @brief The creatures around `owner` that would assist it against the player `victim`
     * (`AnyAssistCreatureInRangeCheck` / `CallOfHelpCreatureInRangeDo`): in 3D range plus both bounding radii,
     * in line of sight. The search covers the creatures the victim sees. */
    fn assistants_of(&mut self, owner: usize, victim: u64, radius: f32, check_faction: bool) -> Vec<usize> {
        let Some(account) = self.account_of(victim) else { return Vec::new() };
        let Some(p) = self.player(account) else { return Vec::new() };
        let enemy_faction = p.fields.get(UNIT_FIELD_FACTIONTEMPLATE);
        let seen: Vec<u64> = p.visible.iter().copied().collect();
        let ms = self.world_ms();
        let map = self.creatures.spawn(owner).map;
        let Some(o) = self.creatures.unit_mut(owner) else { return Vec::new() };
        let o_pos = o.position(ms);
        let o_br = f32_field(&o.fields, UNIT_FIELD_BOUNDINGRADIUS);
        let mut out = Vec::new();
        for g in seen {
            let Some(i) = self.creatures.index_of(g) else { continue };
            if i == owner || !self.can_assist_to(i, owner, enemy_faction, check_faction) {
                continue;
            }
            let Some(c) = self.creatures.unit_mut(i) else { continue };
            let q = c.position(ms);
            let max = radius + o_br + f32_field(&c.fields, UNIT_FIELD_BOUNDINGRADIUS);
            let d2 = (q[0] - o_pos[0]).powi(2) + (q[1] - o_pos[1]).powi(2) + (q[2] - o_pos[2]).powi(2);
            if d2 >= max * max {
                continue;
            }
            let a = [o_pos[0], o_pos[1], o_pos[2]];
            let b = [q[0], q[1], q[2]];
            let terrain = terrain_around(&mut self.terrain, &self.data_dir, map, &[a, b]);
            if los(terrain, a, b) {
                out.push(i);
            }
        }
        out
    }

    /** @brief `Creature::CallAssistance` once per fight: neighbours of the same faction join after the delay. */
    pub(super) fn call_assistance(&mut self, owner: usize, victim: u64) {
        let Some(f) = self.creatures.unit_mut(owner).and_then(|c| c.fight.as_mut()) else { return };
        if f.called_assist {
            return;
        }
        f.called_assist = true;
        let cfg = self.assist;
        if cfg.radius <= 0.0 {
            return;
        }
        let assistants = self.assistants_of(owner, victim, cfg.radius, true);
        if !assistants.is_empty() {
            let due_ms = u64::from(self.world_ms()) + u64::from(cfg.delay_ms);
            self.assist_events.push(AssistEvent { due_ms, owner, victim, assistants });
        }
    }

    /** @brief Due `AssistDelayEvent`s: each assistant still able to help attacks, last found first, and does
     * not call for assistance itself. */
    pub(super) fn update_assist_events(&mut self) {
        let now_ms = u64::from(self.world_ms());
        let (due, wait): (Vec<AssistEvent>, Vec<AssistEvent>) = std::mem::take(&mut self.assist_events).into_iter().partition(|e| e.due_ms <= now_ms);
        self.assist_events = wait;
        let now = unix_now();
        for e in due {
            let Some(account) = self.account_of(e.victim) else { continue };
            let Some(p) = self.player(account) else { continue };
            if p.combat.dead {
                continue;
            }
            let enemy_faction = p.fields.get(UNIT_FIELD_FACTIONTEMPLATE);
            for &a in e.assistants.iter().rev() {
                if self.can_assist_to(a, e.owner, enemy_faction, true) {
                    if super::proc::trace_procs() {
                        eprintln!("mangosd-rs: creature {a} assists {} against {:#x}", e.owner, e.victim);
                    }
                    self.creature_attack_start_assisting(a, e.victim, now);
                }
            }
        }
    }

    /** @brief `CallForHelp(m_callForHelpDist)` each second for fighters more than 10 yards from their spawn. */
    pub(super) fn update_call_for_help(&mut self, dt: i32) {
        let ms = self.world_ms();
        let fighters: Vec<usize> = self.creatures.active().into_iter().filter(|&i| self.creatures.unit(i).is_some_and(|c| c.fight.is_some())).collect();
        let now = unix_now();
        for index in fighters {
            let Some(c) = self.creatures.unit_mut(index) else { continue };
            if c.died_at.is_some() {
                continue;
            }
            let entry = c.entry;
            let pos = c.position(ms);
            let Some(f) = c.fight.as_mut() else { continue };
            if f.help_timer_ms > dt {
                f.help_timer_ms -= dt;
                continue;
            }
            f.help_timer_ms = CALL_FOR_HELP_MS;
            let victim = f.target;
            let home = self.creatures.spawn(index).pos;
            let d2 = (pos[0] - home[0]).powi(2) + (pos[1] - home[1]).powi(2) + (pos[2] - home[2]).powi(2);
            if d2 <= 100.0 {
                continue;
            }
            let range = self.creatures.data().template(entry).map_or(5.0, |t| t.call_for_help_range);
            if range <= 0.0 {
                continue;
            }
            for a in self.assistants_of(index, victim, range, false) {
                if super::proc::trace_procs() {
                    eprintln!("mangosd-rs: creature {a} answers the call for help of {index} against {victim:#x}");
                }
                self.creature_attack_start(a, victim, now);
            }
        }
    }
}
