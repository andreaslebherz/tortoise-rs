/*!
 * @brief Melee combat in the world (M5 step 5): players start and stop auto attack, both sides swing on their
 * attack timers with the `tw-game::melee` formulas, creatures fight back and evade, die, give kill XP (with
 * level ups) and respawn. Changed fields reach every client that sees the unit as values updates.
 *
 * Creatures chase along navmesh paths to a random attack point next to their target (`ChaseMovementGenerator`)
 * and run home along a path when they give up.
 * Not yet: loot, player death beyond "dead until release" (release brings the player back where it fell), spells.
 */

use std::collections::BTreeSet;

use tw_data::pathfind::{Mover, PathInfo, nav, path_type};
use tw_data::terrain_info::{TerrainEnv, TerrainInfo};
use tw_game::melee::{self, Combatant};
use tw_game::stats::FieldStore;
use tw_kernel::fields::{Fields, NoRewrite, Viewer};
use tw_proto::update_block::Block;
use tw_proto::update_fields::unit::*;

use super::*;

/** @brief `ATTACK_DISTANCE`: the shortest melee reach. */
const ATTACK_DISTANCE: f32 = 5.0;
/** @brief `BASE_MELEERANGE_OFFSET`. */
const BASE_MELEERANGE_OFFSET: f32 = 1.33;
/** @brief `UNIT_DEFAULT_MELEE_Z_LIMIT`: squared height difference melee allows. */
const MELEE_Z_LIMIT: f32 = 36.0;
/** @brief MOVEFLAG_MASK_MOVING. */
pub(super) const MOVEFLAG_MASK_MOVING: u32 = 0x0400_60CF;
/** @brief Eye height for line of sight; C++ uses the model's collision height, not loaded yet. */
const LOS_HEIGHT: f32 = 2.0;
/** @brief `Movement.MaxPointsPerPacket`: path points one SMSG_MONSTER_MOVE carries. */
const MAX_POINTS_PER_PACKET: usize = 80;
/** @brief `ThreatRadius`: the least threat area radius around the combat start. */
const THREAT_RADIUS: f32 = 50.0;
/** @brief Seconds without a leash extension before a creature out of its threat area evades. */
const LEASH_EXTENSION_SECS: i64 = 12;
/** @brief Ms an unreachable target is chased before the creature evades. */
const UNREACHABLE_EVADE_MS: i32 = 24_000;
/** @brief `baseMoveSpeed[MOVE_RUN]`. */
const BASE_RUN_SPEED: f32 = 7.0;
/** @brief MoveSplineFlag::Runmode, which C++ adds to every monster move. */
const SPLINE_RUNMODE: u32 = 0x100;
const UNIT_FLAG_IN_COMBAT: u32 = 0x0008_0000;
const UNIT_DYNFLAG_DEAD: u32 = 0x20;

/** @brief Field store view of `tw-kernel` fields. */
pub(super) struct Fs<'a>(pub(super) &'a Fields);

impl FieldStore for Fs<'_> {
    fn get(&self, index: u16) -> u32 {
        self.0.get(index)
    }
    fn set(&mut self, _index: u16, _value: u32) {}
}

/** @brief Writable field store view of `tw-kernel` fields. */
struct FsMut<'a>(&'a mut Fields);

impl FieldStore for FsMut<'_> {
    fn get(&self, index: u16) -> u32 {
        self.0.get(index)
    }
    fn set(&mut self, index: u16, value: u32) {
        self.0.set(index, value);
    }
}

const POWER_RAGE: u32 = 1;
const SKILL_DEFENSE: u32 = 95;
/** @brief Dazed (`SPELL_DAZE`), cast by a creature hitting from behind. */
const DAZED: u32 = 1604;
/** @brief `EQUIPMENT_SLOT_END`. */
const EQUIPMENT_SLOT_END: u32 = 19;
/** @brief Skill slots in the player fields (`PLAYER_MAX_SKILLS`), three words each. */
const PLAYER_MAX_SKILLS: u16 = 128;

/** @brief `roll_chance_f`: one draw, true when the chance beats it. */
fn roll_chance_f(rng: &mut tw_common::rng::MtRand, chance: f32) -> bool {
    f64::from(chance) > rng.rand_chance()
}

/**
 * @brief `Player::UpdateSkill`: raises a skill's value word by `step` up to its max; false when the skill is
 * missing, unlearned (value or max 0) or already at max.
 */
fn update_skill(f: &mut Fields, stats: &mut tw_game::stats::PlayerStats, skill: u32, step: u32) -> bool {
    let Some(slot) = (0..PLAYER_MAX_SKILLS).find(|i| {
        let id = f.get(PLAYER_SKILL_INFO_1_1 + i * 3);
        id != 0 && id & 0xFFFF == skill
    }) else {
        return false;
    };
    let index = PLAYER_SKILL_INFO_1_1 + slot * 3 + 1;
    let data = f.get(index);
    let (value, max) = (data & 0xFFFF, data >> 16);
    if max == 0 || value == 0 || value >= max {
        return false;
    }
    let new = (value + step).min(max);
    f.set(index, new | (max << 16));
    if let Some(e) = stats.skills.get_mut(&skill) {
        e.0 = new as u16;
    }
    true
}

/** @brief A `faction_template` row as hostility needs it (`FactionTemplateEntry`). */
#[derive(Clone, Debug, Default)]
pub struct FactionTemplate {
    pub faction: u32,
    pub our_mask: u32,
    pub hostile_mask: u32,
    pub friendly_mask: u32,
    pub enemies: [u32; 4],
    pub friends: [u32; 4],
}

/** @brief Loads `faction_template` (`ObjectMgr::LoadFactionTemplates`). */
pub fn load_faction_templates(world: &Pool) -> std::collections::HashMap<u32, FactionTemplate> {
    use tw_db::mysql::prelude::Queryable;
    let Ok(mut c) = world.get_conn() else { return Default::default() };
    let rows: Vec<tw_db::mysql::Row> = c
        .query(
            "SELECT id, faction_id, our_mask, hostile_mask, enemy_faction1, enemy_faction2, enemy_faction3, \
             enemy_faction4, friend_faction1, friend_faction2, friend_faction3, friend_faction4, friendly_mask FROM faction_template",
        )
        .unwrap_or_default();
    rows.into_iter()
        .map(|mut r| {
            let mut v = |i: usize| r.take_opt::<u32, _>(i).and_then(Result::ok).unwrap_or(0);
            let id = v(0);
            let t = FactionTemplate {
                faction: v(1),
                our_mask: v(2),
                hostile_mask: v(3),
                enemies: [v(4), v(5), v(6), v(7)],
                friends: [v(8), v(9), v(10), v(11)],
                friendly_mask: v(12),
            };
            (id, t)
        })
        .collect()
}

/** @brief Combat state of a player. */
#[derive(Clone, Debug, Default)]
pub struct PlayerCombat {
    pub target: Option<u64>,
    pub swing_ms: i32,
    pub dead: bool,
    /** @brief Skills raised in combat since login, saved at logout. */
    pub skill_ups: BTreeSet<u32>,
    /** @brief `m_comboTargetGuid` / `m_comboPoints` (warriors: the Overpower mark). */
    pub combo_target: u64,
    pub combo_points: u8,
    /** @brief Reactive timers (ms left): AURA_STATE_DEFENSE (Revenge) and the Overpower mark. */
    pub reactive_defense: i32,
    pub reactive_overpower: i32,
    /** @brief A running charge: world ms it ends, end point, victim (`ChargeMovementGenerator`). */
    pub charge: Option<(u32, [f32; 3], u64)>,
}

pub(super) fn f32_field(f: &Fields, i: u16) -> f32 {
    f32::from_bits(f.get(i))
}

pub(super) fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/** @brief `GetCombatReach(true)`: the combat reach field, at least 1.5. */
pub(super) fn melee_reach(f: &Fields) -> f32 {
    f32_field(f, UNIT_FIELD_COMBATREACH).max(1.5)
}

/** @brief `GetObjectBoundingRadius`. */
pub(super) fn bounding(f: &Fields) -> f32 {
    f32_field(f, UNIT_FIELD_BOUNDINGRADIUS)
}

/** @brief `CanReachWithMeleeAutoAttackAtPosition` (leeway for moving targets not yet): in the plane and in height. */
pub(super) fn in_melee(a: &Fields, a_pos: [f32; 3], b: &Fields, b_pos: [f32; 3]) -> bool {
    let reach = (melee_reach(a) + melee_reach(b) + BASE_MELEERANGE_OFFSET).max(ATTACK_DISTANCE);
    let (dx, dy, dz) = (a_pos[0] - b_pos[0], a_pos[1] - b_pos[1], a_pos[2] - b_pos[2]);
    dx * dx + dy * dy < reach * reach && dz * dz < MELEE_Z_LIMIT
}

/**
 * @brief `ExtrapolateMovement` for straight moves: where a player moving by its flags will be after `ms`
 * (forward, backward and strafing; jumps, turns, pitch and swimming are not extrapolated).
 */
fn extrapolate(m: &MovementInfo, ms: u32) -> [f32; 3] {
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};
    let f = m.flags;
    let pos = [m.pos[0], m.pos[1], m.pos[2]];
    // Root, jumping, falling, pitching, turning and swimming keep the plain position.
    if f & (0x0800 | 0x2000 | 0x4000 | 0x40 | 0x80 | 0x10 | 0x20 | 0x0020_0000) != 0 || f & 0x0F == 0 {
        return pos;
    }
    let walk = f & 0x100 != 0;
    let speed = if f & 0x02 != 0 { 4.5 } else if walk { 2.5 } else { 7.0 };
    let mut o = m.pos[3];
    if f & 0x02 != 0 {
        o += PI;
    } else if f & 0x04 != 0 {
        o += if f & 0x01 != 0 { FRAC_PI_4 } else { FRAC_PI_2 };
    } else if f & 0x08 != 0 {
        o -= if f & 0x01 != 0 { FRAC_PI_4 } else { FRAC_PI_2 };
    }
    let d = speed * ms as f32 / 1000.0;
    [pos[0] + d * o.cos(), pos[1] + d * o.sin(), pos[2]]
}

/** @brief `GetAngle`: direction from `from` to `to` in [0, 2 pi). */
fn angle_to(from: [f32; 3], to: [f32; 3]) -> f32 {
    let a = (to[1] - from[1]).atan2(to[0] - from[0]);
    if a >= 0.0 { a } else { 2.0 * std::f32::consts::PI + a }
}

/** @brief Opens a map's terrain on first use and loads the grids around the given points. */
pub(super) fn terrain_around<'t>(
    cache: &'t mut std::collections::HashMap<u32, Option<TerrainInfo>>, data_dir: &std::path::Path, map: u32,
    points: &[[f32; 3]],
) -> Option<&'t TerrainInfo> {
    let t = cache.entry(map).or_insert_with(|| TerrainInfo::open(data_dir, map).ok()).as_mut()?;
    for p in points {
        t.ensure_around(p[0], p[1]);
    }
    Some(t)
}

/** @brief `IsWithinLOSInMap` between two units on static geometry (no terrain: clear). */
pub(super) fn los(terrain: Option<&TerrainInfo>, a: [f32; 3], b: [f32; 3]) -> bool {
    terrain.is_none_or(|t| t.in_line_of_sight([a[0], a[1], a[2] + LOS_HEIGHT], [b[0], b[1], b[2] + LOS_HEIGHT]))
}

/** @brief Whether the attacker stands in the victim's back half (not in its 180 degree front arc). */
pub(super) fn behind(victim_pos: [f32; 4], attacker: [f32; 3]) -> bool {
    let angle = (attacker[1] - victim_pos[1]).atan2(attacker[0] - victim_pos[0]);
    let mut d = angle - victim_pos[3];
    while d > std::f32::consts::PI {
        d -= 2.0 * std::f32::consts::PI;
    }
    while d < -std::f32::consts::PI {
        d += 2.0 * std::f32::consts::PI;
    }
    d.abs() > std::f32::consts::FRAC_PI_2
}

/** @brief SMSG_ATTACKSTART: attacker, victim (full GUIDs). */
fn attack_start(attacker: u64, victim: u64) -> Packet {
    let mut w = Writer::new();
    w.u64(attacker).u64(victim);
    Packet::new(op::SMSG_ATTACKSTART, w.into_bytes())
}

/** @brief SMSG_ATTACKSTOP: attacker, victim (packed), 0. */
pub(super) fn attack_stop(attacker: u64, victim: u64) -> Packet {
    let mut b = Vec::new();
    melee::write_packed_guid(&mut b, attacker);
    melee::write_packed_guid(&mut b, victim);
    b.extend_from_slice(&0u32.to_le_bytes());
    Packet::new(op::SMSG_ATTACKSTOP, b)
}

/** @brief SMSG_MONSTER_MOVE for a linear path (`WriteMonsterMove` + `WriteLinearPath`, first packet): count - 1 offsets. */
fn monster_move(guid: u64, m: &crate::creatures::Motion) -> Packet {
    let mut b = Vec::new();
    let f3 = |b: &mut Vec<u8>, v: [f32; 3]| v.iter().for_each(|x| b.extend_from_slice(&x.to_le_bytes()));
    melee::write_packed_guid(&mut b, guid);
    f3(&mut b, m.points[0]);
    b.extend_from_slice(&m.id.to_le_bytes());
    match m.facing {
        Some(o) => {
            b.push(4); // MonsterMoveFacingAngle
            b.extend_from_slice(&o.to_le_bytes());
        }
        None => b.push(0), // MonsterMoveNormal
    }
    b.extend_from_slice(&SPLINE_RUNMODE.to_le_bytes());
    // C++ points into the spline after its first point; the last index names the destination.
    let real_path = &m.points[1..];
    let mut last_idx = real_path.len() - 1;
    if last_idx > MAX_POINTS_PER_PACKET {
        last_idx = MAX_POINTS_PER_PACKET;
    }
    b.extend_from_slice(&m.times[last_idx + 1].to_le_bytes());
    b.extend_from_slice(&(last_idx as u32 + 1).to_le_bytes());
    let dest = real_path[last_idx];
    f3(&mut b, dest);
    // Every point between start and destination, as packed offsets from the destination. (The C++ source
    // reads as if a three point path carried none, but its packets carry one: the client needs count - 1.)
    {
        for p in &real_path[..last_idx] {
            let mut o = [dest[0] - p[0], dest[1] - p[1], dest[2] - p[2]];
            // [-ZERO] The client freezes on a zero offset.
            if o[0].abs() < 0.25 && o[1].abs() < 0.25 && o[2].abs() < 0.25 {
                o[2] += if o[2] < 0.0 { 0.51 } else { 0.26 };
            }
            let packed = ((o[0] / 0.25) as i32 as u32 & 0x7FF)
                | (((o[1] / 0.25) as i32 as u32 & 0x7FF) << 11)
                | (((o[2] / 0.25) as i32 as u32 & 0x3FF) << 22);
            b.extend_from_slice(&packed.to_le_bytes());
        }
    }
    Packet::new(op::SMSG_MONSTER_MOVE, b)
}

/** @brief A spline packet as `MoveSplineInit::Launch` sends it: compressed when it holds more than 14 bytes. */
fn launch_packet(p: Packet) -> Packet {
    let size = p.body.len() + 2;
    if size > 0x10 && size <= 0xFF {
        return tw_proto::moves::compressed_moves(std::slice::from_ref(&p)).unwrap_or(p);
    }
    p
}

/** @brief SMSG_MONSTER_MOVE with MonsterMoveStop at a position. */
fn monster_stop(guid: u64, at: [f32; 3], id: u32) -> Packet {
    let mut b = Vec::new();
    melee::write_packed_guid(&mut b, guid);
    for v in at {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b.extend_from_slice(&id.to_le_bytes());
    b.push(1); // MonsterMoveStop
    Packet::new(op::SMSG_MONSTER_MOVE, b)
}

/** @brief Path environment of a map without terrain data: dry, open, flat. */
struct NoTerrain;

impl tw_data::pathfind::PathEnv for NoTerrain {
    fn is_swimmable(&self, _: [f32; 3]) -> bool {
        false
    }
    fn collides(&self, _: [f32; 3], _: [f32; 3]) -> bool {
        false
    }
    fn liquid_level(&self, _: [f32; 3]) -> Option<f32> {
        None
    }
    fn ground_z(&self, p: [f32; 3]) -> f32 {
        p[2]
    }
    fn in_no_movement_area(&self) -> bool {
        false
    }
}

impl World {
    /** @brief World time in ms (spline clock). */
    pub(super) fn world_ms(&self) -> u32 {
        self.started.elapsed().as_millis() as u32
    }

    /** @brief Movement abilities of creature `index` (inhabit type). */
    fn creature_mover(&self, index: usize) -> Mover {
        let inhabit = self
            .creatures
            .unit(index)
            .and_then(|c| self.creatures.data().template(c.entry))
            .map_or(7, |t| t.inhabit_type);
        Mover { can_walk: inhabit & 1 != 0, can_swim: inhabit & 2 != 0, can_fly: inhabit & 4 != 0, is_player: false, ignore_pathfinding: false }
    }

    /** @brief `PathFinder::calculate` for creature `index` from where it is now to `dest`. */
    fn path_to(&mut self, index: usize, dest: [f32; 3], force_dest: bool) -> PathInfo {
        self.path_with(index, dest, force_dest, |_| {})
    }

    /** @brief `path_to` with the path finder set up by `configure` first (length limit, steep slopes). */
    pub(super) fn path_with(&mut self, index: usize, dest: [f32; 3], force_dest: bool, configure: impl FnOnce(&mut PathInfo)) -> PathInfo {
        let ms = self.world_ms();
        let mover = self.creature_mover(index);
        let map = self.creatures.spawn(index).map;
        let from4 = self.creatures.unit_mut(index).map_or([0.0; 4], |c| c.position(ms));
        let from = [from4[0], from4[1], from4[2]];
        let mut path = PathInfo::new(mover);
        configure(&mut path);
        let terrain = terrain_around(&mut self.terrain, &self.data_dir, map, &[from, dest]);
        let query = terrain.and_then(|t| t.move_map()).and_then(|m| m.query());
        match terrain {
            Some(t) => path.calculate(query.as_ref(), &TerrainEnv { terrain: t }, from, dest, force_dest),
            None => path.calculate(None, &NoTerrain, from, dest, force_dest),
        }
        path
    }

    /** @brief Launches a run of creature `index` along `points` (`MoveSplineInit::Launch`) and tells its viewers. */
    pub(super) fn move_along(&mut self, index: usize, mut points: Vec<[f32; 3]>, facing: Option<f32>) {
        let ms = self.world_ms();
        let guid = tw_world::creature::CreatureData::full_guid(self.creatures.spawn(index));
        let speed = {
            let Some(c) = self.creatures.unit(index) else { return };
            BASE_RUN_SPEED * self.creatures.data().template(c.entry).map_or(1.0, |t| t.speed_run.max(0.1))
        };
        self.spline_id = self.spline_id.wrapping_add(1);
        let id = self.spline_id;
        let Some(c) = self.creatures.unit_mut(index) else { return };
        let from = c.position(ms);
        if points.len() < 2 {
            return;
        }
        // The spline starts where the unit is now, whatever the path finder started from.
        points[0] = [from[0], from[1], from[2]];
        // Points past the first packet would follow in more packets in C++; keep the moves those cover.
        points.truncate(MAX_POINTS_PER_PACKET + 2);
        let m = crate::creatures::Motion::new(points, speed, ms, id, facing);
        let packet = launch_packet(monster_move(guid, &m));
        c.motion = Some(m);
        self.send_to_viewers(guid, &packet);
    }

    /** @brief Stops a running creature where it is now (`StopMoving`: a stop spline with its own id). */
    pub(super) fn stop_moving(&mut self, index: usize) {
        let ms = self.world_ms();
        let guid = tw_world::creature::CreatureData::full_guid(self.creatures.spawn(index));
        let Some(c) = self.creatures.unit_mut(index) else { return };
        let at = c.position(ms);
        if c.motion.take().is_none() {
            return;
        }
        c.pos = at;
        self.spline_id = self.spline_id.wrapping_add(1);
        self.send_to_viewers(guid, &launch_packet(monster_stop(guid, [at[0], at[1], at[2]], self.spline_id)));
    }

    /** @brief `ChaseMovementGenerator::Update` for creature `index` chasing the player of `account`. */
    fn update_chase(&mut self, index: usize, account: u32, dt: i32) {
        let ms = self.world_ms();
        let Some(p) = self.sessions.get(&account).and_then(|s| s.player.as_ref()) else { return };
        let p_pos = [p.movement.pos[0], p.movement.pos[1], p.movement.pos[2]];
        let p_moving = p.movement.flags & MOVEFLAG_MASK_MOVING != 0;
        let p_bounding = bounding(&p.fields);
        let Some(c) = self.creatures.unit_mut(index) else { return };
        let moving = c.moving(ms);
        let c4 = c.position(ms);
        let c_pos = [c4[0], c4[1], c4[2]];
        let dest = c.motion.as_ref().map(|m| m.destination());
        let c_bounding = bounding(&c.fields);
        let max_chase = melee_reach(&c.fields) + BASE_MELEERANGE_OFFSET;
        // CanReachWithMeleeAutoAttack, the reach the unreachable-target timer asks about.
        let in_reach = in_melee(&c.fields, c_pos, &p.fields, p_pos);
        let Some(f) = &mut c.fight else { return };

        let mut interrupted = false;
        f.chase_check_ms -= dt;
        if f.chase_check_ms <= 0 {
            f.chase_check_ms = 100;
            let sizes = c_bounding + p_bounding;
            let close = dist(c_pos, p_pos) <= sizes + 0.5;
            let overlapping = dist(c_pos, p_pos) < sizes;
            if moving && (overlapping || (!p_moving && dest.is_some_and(|d| dist(d, p_pos) > sizes + 0.5) && close)) {
                interrupted = true;
            } else {
                let allowed = max_chase - 0.5;
                // IsWithinDist3d adds the bounding radius of the unit it is asked on.
                let mut moved = dist(p_pos, f.chase_last) >= 0.5 + p_bounding;
                if !moved && !moving {
                    moved = dist(c_pos, f.chase_last) >= allowed;
                }
                if moved {
                    f.recalc = true;
                    f.need_path = true;
                }
            }
        }
        // Unreachable: the last path did not reach and the target is out of melee reach.
        if !f.reachable && !in_reach {
            f.unreachable_ms += dt;
        } else {
            f.unreachable_ms = 0;
        }
        if !moving || interrupted {
            c.pos[3] = angle_to(c_pos, p_pos);
            // A chaser that stands keeps its leash: mobs chase forever if you stop now and then.
            f.leash_timer_ms -= dt;
            if f.leash_timer_ms <= 0 {
                f.leash_timer_ms = 5000;
                f.leash_ext = unix_now();
            }
        } else if f.recalc {
            f.leash_timer_ms = 5000;
            f.need_path = true;
        }
        let need = std::mem::take(&mut f.need_path) && f.recalc;
        if interrupted {
            self.stop_moving(index);
        }
        if need {
            self.set_chase_target(index, account);
        }
    }

    /** @brief `TargetedMovementGeneratorMedium::_setTargetLocation` for a melee chase (no offset). */
    fn set_chase_target(&mut self, index: usize, account: u32) {
        let ms = self.world_ms();
        let Some(p) = self.sessions.get(&account).and_then(|s| s.player.as_ref()) else { return };
        let (p_pos, p_guid) = ([p.movement.pos[0], p.movement.pos[1], p.movement.pos[2]], p.guid);
        let p_move = p.movement;
        let p_moving = p.movement.flags & MOVEFLAG_MASK_MOVING != 0;
        let p_bounding = bounding(&p.fields);
        let map = self.creatures.spawn(index).map;
        let attackers = self.creatures.active().into_iter().filter(|&i| self.creatures.unit(i).and_then(|c| c.fight).is_some_and(|f| f.target == p_guid)).count();
        let Some(c) = self.creatures.unit_mut(index) else { return };
        let c4 = c.position(ms);
        let c_pos = [c4[0], c4[1], c4[2]];
        let (c_bounding, c_reach) = (bounding(&c.fields), melee_reach(&c.fields));
        let in_reach = in_melee(&c.fields, c_pos, &p.fields, p_pos);
        let terrain = terrain_around(&mut self.terrain, &self.data_dir, map, &[c_pos, p_pos]);
        let sight = los(terrain, c_pos, p_pos);
        if in_reach && sight {
            return;
        }

        // Unit::GetRandomAttackPoint: a spot next to the target, spread by the number of attackers.
        let mut angle = angle_to(p_pos, c_pos);
        let mut size = p_bounding + c_bounding;
        if size < 0.1 {
            size = 1.5;
        }
        let n = if p_moving { 0 } else { attackers.saturating_sub(1) };
        if n > 0 {
            let r = self.rng.exc() as f32;
            angle += ((std::f32::consts::FRAC_PI_2 - std::f32::consts::PI * r) * n as f32 / size) * 0.3;
        }
        let spot = c_bounding + p_bounding + self.rng.exc() as f32 * (c_reach - c_bounding);
        // A moving player is aimed at where it will be in 200 ms.
        let base = if p_moving { extrapolate(&p_move, 200) } else { p_pos };
        let d = ((base[0] - c_pos[0]).powi(2) + (base[1] - c_pos[1]).powi(2) + (base[2] - c_pos[2]).powi(2)).sqrt();
        let point = if spot > d {
            c_pos
        } else {
            let nz = (c_pos[2] - base[2]) / d;
            let nxy = (1.0 - nz * nz).sqrt();
            let want = [base[0] + spot * angle.cos() * nxy, base[1] + spot * angle.sin() * nxy, base[2] + spot * nz];
            let walk = nav::GROUND | nav::WATER | nav::MAGMA | nav::SLIME;
            terrain.and_then(|t| t.walk_hit_position(base, want, walk, 20.0, true)).unwrap_or(p_pos)
        };

        if let Some(f) = self.creatures.unit_mut(index).and_then(|c| c.fight.as_mut()) {
            f.chase_last = p_pos;
        }
        let path = self.path_to(index, point, false);
        let kind = path.path_type();
        let reachable = kind & (path_type::NORMAL | path_type::DEST_FORCED) != 0;
        if let Some(f) = self.creatures.unit_mut(index).and_then(|c| c.fight.as_mut()) {
            f.reachable = reachable;
        }
        if kind == path_type::NOPATH {
            return;
        }
        if let Some(f) = self.creatures.unit_mut(index).and_then(|c| c.fight.as_mut()) {
            f.recalc = false;
        }
        let len = path.length();
        if (len < 0.4
            || (len < 4.0 && p_pos[2] - c_pos[2] > 10.0)
            || kind & (path_type::NOPATH | path_type::INCOMPLETE) != 0
            || !reachable)
            && sight
        {
            if self.creatures.unit_mut(index).is_some_and(|c| c.moving(ms)) {
                self.stop_moving(index);
            }
            return;
        }
        self.move_along(index, path.points().to_vec(), None);
        if let Some(f) = self.creatures.unit_mut(index).and_then(|c| c.fight.as_mut()) {
            f.chase_check_ms = 500;
        }
    }

    /** @brief The player's absorb shields soak a swing (`CalculateDamageAbsorbAndResist`); broken shields leave
     * with their aura packets. */
    fn player_absorb(&mut self, account: u32, r: &mut melee::SwingResult) {
        let game = &self.game;
        let Some(p) = self.sessions.get_mut(&account).and_then(|x| x.player.as_mut()) else { return };
        let ad = tw_game::aura::AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        let absorbed = p.auras.absorb_damage(&ad, r.school_mask, r.damage as i32);
        r.apply_absorb(absorbed);
        if absorbed > 0 {
            tw_world::login_state::sync_auras(game, &mut p.auras, &mut p.stats, &mut p.fields);
            let packets: Vec<Packet> = p.auras.packets.drain(..).map(|(o, b)| Packet::new(o, b)).collect();
            if let Some(s) = self.sessions.get_mut(&account) {
                s.outbox.extend(packets);
            }
        }
    }

    /** @brief The player combatant snapshot. */
    pub(super) fn player_combatant(game: &tw_game::data::GameData, p: &InWorld) -> Combatant {
        let f = &p.fields;
        let fs = Fs(f);
        let stats = &p.stats;
        let level = f.get(UNIT_FIELD_LEVEL);
        let weapon_skill = [stats.weapon_skill(&fs, 0), stats.weapon_skill(&fs, 1), stats.weapon_skill(&fs, 2)];
        let shield = stats.offhand_item.is_some_and(|i| i.class == 4 && !i.broken);
        Combatant {
            guid: p.guid,
            is_player: true,
            level,
            weapon_skill,
            defense_skill: stats.skill_value(95),
            standing: f.get(UNIT_FIELD_BYTES_1) & 0xFF == 0,
            intellect: f.get(UNIT_FIELD_STAT0 + 3) as i32 as f32,
            spirit: f.get(UNIT_FIELD_STAT0 + 4) as i32 as f32,
            crit_pct: [
                f32_field(f, PLAYER_CRIT_PERCENTAGE),
                f32_field(f, PLAYER_CRIT_PERCENTAGE),
                f32_field(f, PLAYER_RANGED_CRIT_PERCENTAGE),
            ],
            dodge_pct: f32_field(f, PLAYER_DODGE_PERCENTAGE),
            parry_pct: f32_field(f, PLAYER_PARRY_PERCENTAGE),
            block_pct: f32_field(f, PLAYER_BLOCK_PERCENTAGE),
            can_parry: stats.can_parry
                && (stats.weapon(&fs, 0, true, true).is_some() || stats.weapon(&fs, 1, true, true).is_some()),
            can_block: stats.can_block && shield,
            shield_block_value: stats.shield_block_value(&fs),
            has_offhand_weapon: stats.weapon(&fs, 1, true, true).is_some(),
            wand_user: matches!(p.class, 5 | 8 | 9),
            damage: [
                (f32_field(f, UNIT_FIELD_MINDAMAGE), f32_field(f, UNIT_FIELD_MAXDAMAGE)),
                (f32_field(f, UNIT_FIELD_MINOFFHANDDAMAGE), f32_field(f, UNIT_FIELD_MAXOFFHANDDAMAGE)),
                (f32_field(f, UNIT_FIELD_MINRANGEDDAMAGE), f32_field(f, UNIT_FIELD_MAXRANGEDDAMAGE)),
            ],
            armor: f.get(UNIT_FIELD_RESISTANCES) as i32,
            melee_school_mask: 1,
            creature_type: game.player_creature_type(u32::from(p.race), p.auras.form),
            resistances: std::array::from_fn(|i| f.get(UNIT_FIELD_RESISTANCES + i as u16) as i32),
            // GetAttackTime: the float fields, truncated.
            attack_time: [
                f32_field(f, UNIT_FIELD_BASEATTACKTIME) as u32,
                f32_field(f, UNIT_FIELD_BASEATTACKTIME + 1) as u32,
                f32_field(f, UNIT_FIELD_RANGEDATTACKTIME) as u32,
            ],
            damage_total_pct: std::array::from_fn(|att| stats.damage_total_pct(att)),
            immune_school_mask: melee::immune_school_mask(&p.auras),
            aura_mods: melee::aura_mods(&p.auras, &tw_game::aura::AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules }),
            ..Combatant::default()
        }
    }

    /**
     * @brief The creature combatant snapshot against an opponent of `target_level`: skills are
     * `GetLevelForTarget` x 5 (world bosses: target level + `WorldBossLevelDiff`).
     */
    pub(super) fn creature_combatant(&self, index: usize, target_level: u32) -> Option<Combatant> {
        let b = self.creatures.unit(index)?;
        let f = &b.fields;
        let level = f.get(UNIT_FIELD_LEVEL);
        let template = self.creatures.data().template(b.entry);
        // CREATURE_ELITE_WORLDBOSS
        let level_for_target = if template.is_some_and(|t| t.rank == 3) {
            (target_level + self.world_boss_level_diff).clamp(1, 255)
        } else {
            level
        };
        let flags_extra = template.map_or(0, |t| t.flags_extra);
        Some(Combatant {
            guid: tw_world::creature::CreatureData::full_guid(self.creatures.spawn(index)),
            level,
            level_for_target,
            weapon_skill: [level_for_target * 5; 3],
            defense_skill: level_for_target * 5,
            standing: true,
            damage: [
                (f32_field(f, UNIT_FIELD_MINDAMAGE), f32_field(f, UNIT_FIELD_MAXDAMAGE)),
                (f32_field(f, UNIT_FIELD_MINOFFHANDDAMAGE), f32_field(f, UNIT_FIELD_MAXOFFHANDDAMAGE)),
                (f32_field(f, UNIT_FIELD_MINRANGEDDAMAGE), f32_field(f, UNIT_FIELD_MAXRANGEDDAMAGE)),
            ],
            armor: f.get(UNIT_FIELD_RESISTANCES) as i32,
            // CREATURE_FLAG_EXTRA_NO_PARRY 0x4, NO_BLOCK 0x10, NO_CRUSH 0x20, ALWAYS_CRUSH 0x2000.
            no_parry: flags_extra & 0x4 != 0,
            no_block: flags_extra & 0x10 != 0,
            no_crush: flags_extra & 0x20 != 0,
            always_crush: flags_extra & 0x2000 != 0,
            melee_school_mask: 1 << template.map_or(0, |t| t.dmg_school),
            creature_type: template.map_or(0, |t| t.creature_type),
            resistances: std::array::from_fn(|i| f.get(UNIT_FIELD_RESISTANCES + i as u16) as i32),
            // GetAttackTime: the float fields, truncated.
            attack_time: [
                f32_field(f, UNIT_FIELD_BASEATTACKTIME) as u32,
                f32_field(f, UNIT_FIELD_BASEATTACKTIME + 1) as u32,
                f32_field(f, UNIT_FIELD_RANGEDATTACKTIME) as u32,
            ],
            damage_total_pct: [1.0; 3],
            immune_school_mask: template.map_or(0, |t| t.school_immune_mask)
                | b.auras.as_ref().map_or(0, melee::immune_school_mask),
            aura_mods: b.auras.as_ref().map_or_else(Vec::new, |a| {
                let game = &self.game;
                melee::aura_mods(a, &tw_game::aura::AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules })
            }),
            ..Combatant::default()
        })
    }

    /** @brief Sends a packet to every other client that sees `guid`. */
    pub(super) fn send_to_viewers_except(&mut self, guid: u64, packet: &Packet) {
        for s in self.sessions.values_mut() {
            if let Some(p) = &s.player
                && p.guid != guid
                && p.visible.contains(&guid)
            {
                s.outbox.push(packet.clone());
            }
        }
    }

    /** @brief Sends a packet to every client that sees `guid` (and to the unit itself if it is a player). */
    pub(super) fn send_to_viewers(&mut self, guid: u64, packet: &Packet) {
        for s in self.sessions.values_mut() {
            if let Some(p) = &s.player
                && (p.guid == guid || p.visible.contains(&guid))
            {
                s.outbox.push(packet.clone());
            }
        }
    }

    /** @brief CMSG_ATTACKSWING: start auto attack against a creature in view. */
    pub(super) fn attack_swing(&mut self, account: u32, target: u64) -> Vec<Packet> {
        let Some(index) = self.creatures.index_of(target) else { return Vec::new() };
        let alive = self.creatures.unit(index).is_some_and(|b| b.died_at.is_none() && b.fields.get(UNIT_FIELD_HEALTH) > 0);
        let Some(p) = self.player_mut(account) else { return Vec::new() };
        if !alive || p.combat.dead {
            return Vec::new();
        }
        p.combat.target = Some(target);
        p.fields.set(UNIT_FIELD_TARGET, target as u32);
        p.fields.set(UNIT_FIELD_TARGET + 1, (target >> 32) as u32);
        let guid = p.guid;
        self.send_to_viewers(guid, &attack_start(guid, target));
        Vec::new()
    }

    /** @brief `Spell::OnSpellLaunch` for a charge: swing delay, path to the victim's hitbox, a spline for
     * the player at 4 x run speed (at most 24), auto attack once it ends. */
    pub(super) fn launch_charge(&mut self, account: u32, target: u64) {
        let ms = self.world_ms();
        let Some(index) = self.creatures.index_of(target) else { return };
        let Some(c) = self.creatures.unit_mut(index) else { return };
        let v4 = c.position(ms);
        let victim = [v4[0], v4[1], v4[2]];
        let v_bound = bounding(&c.fields);
        let Some(p) = self.sessions.get(&account).and_then(|s| s.player.as_ref()) else { return };
        let from = [p.movement.pos[0], p.movement.pos[1], p.movement.pos[2]];
        let reach = melee_reach(&p.fields);
        let map = p.map;
        let guid = p.guid;
        // GetSpeed(MOVE_RUN) x 4, capped at 24 (speed auras are not taken into account here).
        let speed = (BASE_RUN_SPEED * 4.0).min(24.0);
        let mover = Mover { can_walk: true, can_swim: true, can_fly: false, is_player: true, ignore_pathfinding: false };
        let mut points: Vec<[f32; 3]> = {
            let mut path = PathInfo::new(mover);
            let terrain = terrain_around(&mut self.terrain, &self.data_dir, map, &[from, victim]);
            let query = terrain.and_then(|t| t.move_map()).and_then(|m| m.query());
            match terrain {
                Some(t) => path.calculate(query.as_ref(), &TerrainEnv { terrain: t }, from, victim, false),
                None => path.calculate(None, &NoTerrain, from, victim, false),
            }
            path.points().to_vec()
        };
        if points.len() < 2 {
            points = vec![from, victim];
        }
        // UpdateForMelee: stop at melee reach of the victim (its size counts in IsWithinDist3d).
        let reach_to = reach + v_bound;
        if dist(from, victim) <= reach_to {
            points = vec![from, from];
        } else if let Some(i) = (1..points.len()).find(|&i| dist(points[i], victim) <= reach_to) {
            let prev = points[i - 1];
            let dir = [victim[0] - prev[0], victim[1] - prev[1], victim[2] - prev[2]];
            let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt().max(0.001);
            let go = dist(prev, victim) - reach_to;
            points[i] = [prev[0] + dir[0] * go / len, prev[1] + dir[1] * go / len, prev[2] + dir[2] * go / len];
            points.truncate(i + 1);
        }
        points[0] = from;
        points.truncate(MAX_POINTS_PER_PACKET + 2);
        self.spline_id = self.spline_id.wrapping_add(1);
        let facing = Some((victim[1] - from[1]).atan2(victim[0] - from[0]));
        let motion = crate::creatures::Motion::new(points, speed, ms, self.spline_id, facing);
        let end = motion.destination();
        let packet = launch_packet(monster_move(guid, &motion));
        let Some(p) = self.player_mut(account) else { return };
        let delay = 200 + (40.0 * dist(from, victim)) as i32;
        p.combat.swing_ms += delay;
        p.combat.charge = Some((ms + motion.duration(), end, target));
        if let Some(s) = self.sessions.get_mut(&account) {
            s.outbox.push(packet.clone());
        }
        self.send_to_viewers_except(guid, &packet);
    }

    /** @brief Finished charges: the player stands at the end point and attacks (`Finalize`). */
    pub(super) fn update_charges(&mut self) {
        let ms = self.world_ms();
        let accounts: Vec<u32> = self.sessions.keys().copied().collect();
        for account in accounts {
            let Some(p) = self.player_mut(account) else { continue };
            let Some((end_ms, end, target)) = p.combat.charge else { continue };
            if ms.wrapping_sub(end_ms) > u32::MAX / 2 {
                continue;
            }
            p.combat.charge = None;
            p.movement.pos[0] = end[0];
            p.movement.pos[1] = end[1];
            p.movement.pos[2] = end[2];
            p.seen_from = None;
            if p.combat.target != Some(target) {
                let out = self.attack_swing(account, target);
                if let Some(s) = self.sessions.get_mut(&account) {
                    s.outbox.extend(out);
                }
            }
        }
    }

    /** @brief CMSG_ATTACKSTOP. */
    pub(super) fn attack_stop_handler(&mut self, account: u32) -> Vec<Packet> {
        let Some(p) = self.player_mut(account) else { return Vec::new() };
        let Some(target) = p.combat.target.take() else { return Vec::new() };
        let guid = p.guid;
        self.send_to_viewers(guid, &attack_stop(guid, target));
        Vec::new()
    }

    /** @brief One combat pass per tick: player swings, creature swings, deaths, decay and respawns. */
    pub(super) fn update_combat(&mut self) {
        let dt = TICK.as_millis() as i32;
        let now = unix_now();
        let mut changed_creatures: BTreeSet<usize> = BTreeSet::new();
        let accounts: Vec<u32> = self.sessions.keys().copied().collect();

        // Players swing at their targets.
        for &account in &accounts {
            let Some(p) = self.sessions.get(&account).and_then(|s| s.player.as_ref()) else { continue };
            let Some(target) = p.combat.target else { continue };
            let Some(index) = self.creatures.index_of(target) else {
                self.attack_stop_handler(account);
                continue;
            };
            let p_pos = [p.movement.pos[0], p.movement.pos[1], p.movement.pos[2]];
            let swing = p.combat.swing_ms - dt;
            let attack_time = f32_field(&p.fields, UNIT_FIELD_BASEATTACKTIME) as i32;
            let Some(c) = self.creatures.unit(index) else { continue };
            if c.died_at.is_some() {
                self.attack_stop_handler(account);
                continue;
            }
            let ms = self.world_ms();
            let c_pos = {
                let c = self.creatures.unit_mut(index).expect("creature");
                let q = c.position(ms);
                [q[0], q[1], q[2]]
            };
            let Some(c) = self.creatures.unit(index) else { continue };
            let p = self.sessions[&account].player.as_ref().expect("player");
            let reach = in_melee(&p.fields, p_pos, &c.fields, c_pos);
            let p = self.player_mut(account).expect("player");
            p.combat.swing_ms = swing.max(0);
            if swing > 0 || !reach {
                continue;
            }
            p.combat.swing_ms = attack_time.max(100);
            // A queued next-swing spell (Heroic Strike, Cleave) is cast instead of the swing.
            if p.casting.melee.is_some() {
                let out = self.finish_melee_cast(account, target);
                let ok = self.player_mut(account).is_some_and(|p| p.casting.last_ok);
                if let Some(s) = self.sessions.get_mut(&account) {
                    s.outbox.extend(out);
                }
                if ok {
                    continue;
                }
            }
            let p = self.sessions[&account].player.as_ref().expect("player");
            let attacker = Self::player_combatant(&self.game, p);
            let Some(victim) = self.creature_combatant(index, attacker.level) else { continue };
            let r = melee::calculate(&attacker, &victim, melee::BASE_ATTACK, false, &mut self.rng);
            // ProcDamageAndSpell (attacker side): weapon skill training. Aura procs follow with the cast pipeline.
            if tw_game::swing::proc_ex(&r) & tw_game::swing::SKILL_TRAINING_EX != 0 {
                self.update_combat_skills(account, melee::BASE_ATTACK, false, victim.level_for_target);
            }
            // ProcDamageAndSpell (attacker side): a dodged warrior swing marks the target for Overpower.
            if r.outcome == melee::Outcome::Dodge && self.player_mut(account).is_some_and(|p| p.class == 1) {
                self.add_combo_points(account, victim.guid, 1);
                if let Some(p) = self.player_mut(account) {
                    p.combat.reactive_overpower = 4000;
                }
            }
            // ProcDamageAndSpell: aura procs of both sides, before the damage lands.
            self.proc_damage_and_spell(proc::ProcSide::Player(account), Some(proc::ProcSide::Creature(index)), proc::ProcHit::swing(&r, melee::BASE_ATTACK));
            if self.creatures.unit(index).is_none_or(|c| c.died_at.is_some()) {
                continue;
            }
            // DealMeleeDamage: the creature's parry haste, then DealDamage.
            if r.outcome == melee::Outcome::Parry
                && let Some(f) = self.creatures.unit_mut(index).and_then(|cm| cm.fight.as_mut())
                && let Some(t) = tw_game::swing::parry_haste(f.swing_ms, victim.attack_time[0])
            {
                f.swing_ms = t;
            }
            let victim_health = self.creatures.unit(index).map_or(0, |c| c.fields.get(UNIT_FIELD_HEALTH));
            if r.damage == 0 {
                if matches!(r.outcome, melee::Outcome::Parry | melee::Outcome::Dodge) && r.clean_damage != 0 {
                    self.reward_rage(account, (r.clean_damage as f64 * 0.75) as u32, true);
                }
            } else {
                self.reward_rage(account, r.damage, true);
                if victim_health > r.damage {
                    self.durability_roll();
                }
            }
            let c = self.creatures.unit_mut(index).expect("creature");
            let health = c.fields.get(UNIT_FIELD_HEALTH).saturating_sub(r.damage);
            c.fields.set(UNIT_FIELD_HEALTH, health);
            changed_creatures.insert(index);
            // SetInCombatWith: every hit extends the creature's leash.
            if let Some(f) = &mut c.fight {
                f.leash_ext = now;
            }
            if c.fight.is_none() && health > 0 {
                // AttackedBy: the creature turns on its attacker.
                self.creature_attack_start(index, attacker.guid, now);
            }
            if health == 0 {
                self.creature_died(index, account, now);
            }
            // SendAttackStateUpdate comes after the damage, the kill included.
            let packet = Packet::new(op::SMSG_ATTACKERSTATEUPDATE, melee::attacker_state_update(attacker.guid, victim.guid, &r));
            self.send_to_viewers(attacker.guid, &packet);
        }

        // Creatures swing back, give up, or decay.
        for index in self.creatures.active() {
            let Some(c) = self.creatures.unit(index) else { continue };
            if c.died_at.is_some() {
                if now >= c.corpse_until {
                    self.creatures.despawn(index, now);
                    self.refresh_views();
                }
                continue;
            }
            let Some(fight) = c.fight else { continue };
            let home = self.creatures.spawn(index).pos;
            let ms = self.world_ms();
            let c_pos = self.creatures.unit_mut(index).expect("creature").position(ms);
            let Some(c) = self.creatures.unit(index) else { continue };
            let target = self
                .sessions
                .iter()
                .find(|(_, s)| s.player.as_ref().is_some_and(|p| p.guid == fight.target && !p.combat.dead))
                .map(|(&a, _)| a);
            let Some(account) = target else {
                self.evade(index);
                changed_creatures.insert(index);
                continue;
            };
            let p = self.sessions[&account].player.as_ref().expect("player");
            let p_pos3 = [p.movement.pos[0], p.movement.pos[1], p.movement.pos[2]];
            let p_pos4 = p.movement.pos;
            let _ = home;
            // IsOutOfThreatArea: both out of the radius around the combat start (each with its own size),
            // and nothing extended the leash for 12 s; or the target stayed unreachable for 24 s.
            let level_diff = (p.fields.get(UNIT_FIELD_LEVEL) as i32 - c.fields.get(UNIT_FIELD_LEVEL) as i32).max(-25);
            let attack_distance = (20.0 - level_diff as f32).max(5.0);
            let radius = (attack_distance * 1.5).max(THREAT_RADIUS);
            let start = fight.combat_start;
            let creature_in = dist([c_pos[0], c_pos[1], c_pos[2]], start) < radius + bounding(&c.fields);
            let target_in = dist(p_pos3, start) < radius + bounding(&p.fields);
            if (!creature_in && !target_in && fight.leash_ext + LEASH_EXTENSION_SECS < now)
                || fight.unreachable_ms > UNREACHABLE_EVADE_MS
            {
                self.evade(index);
                changed_creatures.insert(index);
                continue;
            }
            let reach = in_melee(&c.fields, [c_pos[0], c_pos[1], c_pos[2]], &p.fields, p_pos3);
            let attack_time = f32::from_bits(c.fields.get(UNIT_FIELD_BASEATTACKTIME)) as i32;
            // Stunned (Charge Stun and the like) or feared (CAN_NOT_REACT): no chase, no swing. Rooted: swings only.
            let control = self.creature_control(index);
            if self.update_creature_fear(index, control, dt) || control.stunned {
                continue;
            }
            // A cast bar with the movement interrupt flag holds the chase; a ranged caster neither chases
            // nor swings (CF_MAIN_RANGED_SPELL); any cast holds the swing (IsNonMeleeSpellCasted).
            let (cast_holds, casting, ranged) = self.creatures.unit(index).map_or((false, false, false), |c| {
                (c.cast.is_some_and(|k| k.stops_movement), c.cast.is_some(), c.ai.as_ref().is_some_and(|a| a.ranged))
            });
            if control.rooted || cast_holds || ranged {
                if self.creatures.unit_mut(index).is_some_and(|c| c.moving(ms)) {
                    self.stop_moving(index);
                }
            } else {
                self.update_chase(index, account, dt);
            }
            let Some(fight) = self.creatures.unit(index).and_then(|c| c.fight) else { continue };
            let swing = fight.swing_ms - dt;
            if let Some(cm) = self.creatures.unit_mut(index) {
                cm.fight = Some(Fight { swing_ms: swing.max(0), ..fight });
            }
            if swing > 0 || !reach || casting || ranged {
                continue;
            }
            let p = self.sessions[&account].player.as_ref().expect("player");
            let victim = Self::player_combatant(&self.game, p);
            let Some(attacker) = self.creature_combatant(index, victim.level) else { continue };
            let from_behind = behind(p_pos4, [c_pos[0], c_pos[1], c_pos[2]]);
            let mut r = melee::calculate(&attacker, &victim, melee::BASE_ATTACK, from_behind, &mut self.rng);
            if r.damage > 0 {
                self.player_absorb(account, &mut r);
            }
            if let Some(f) = self.creatures.unit_mut(index).and_then(|cm| cm.fight.as_mut()) {
                f.swing_ms = attack_time.max(100);
            }
            // ProcDamageAndSpell (victim side): defense skill training.
            if tw_game::swing::proc_ex(&r) & tw_game::swing::SKILL_TRAINING_EX != 0 {
                self.update_combat_skills(account, melee::BASE_ATTACK, true, attacker.level_for_target);
            }
            // ProcDamageAndSpell (victim side): dodge, parry or block set AURA_STATE_DEFENSE for 4 s (Revenge).
            if matches!(r.outcome, melee::Outcome::Dodge | melee::Outcome::Parry | melee::Outcome::Block) {
                let skip_rogue_dodge = r.outcome == melee::Outcome::Dodge && self.player_mut(account).is_some_and(|p| p.class == 4);
                if !skip_rogue_dodge {
                    self.set_defense_state(account);
                }
            }
            // ProcDamageAndSpell: aura procs of both sides, before the damage lands.
            self.proc_damage_and_spell(proc::ProcSide::Creature(index), Some(proc::ProcSide::Player(account)), proc::ProcHit::swing(&r, melee::BASE_ATTACK));
            // DealMeleeDamage: the player's parry haste, then DealDamage (rage taken, durability).
            if r.outcome == melee::Outcome::Parry
                && let Some(p) = self.player_mut(account)
                && let Some(t) = tw_game::swing::parry_haste(p.combat.swing_ms, victim.attack_time[0])
            {
                p.combat.swing_ms = t;
            }
            let victim_health = self.player_mut(account).map_or(0, |p| p.fields.get(UNIT_FIELD_HEALTH));
            if r.damage != 0 && victim_health > r.damage {
                self.reward_rage(account, r.damage, false);
                self.durability_roll();
            }
            // Daze from behind: rolled as C++ does; the Dazed aura (1604) waits for creature casts (step 7).
            if r.damage != 0 && from_behind {
                let defense = self.player_mut(account).map_or(0, |p| p.stats.skill_value(SKILL_DEFENSE));
                let chance = tw_game::swing::daze_chance(victim.level, attacker.level * 5, defense);
                if roll_chance_f(&mut self.rng, chance) {
                    self.apply_creature_aura(account, attacker.guid, DAZED);
                }
            }
            let p = self.player_mut(account).expect("player");
            let health = p.fields.get(UNIT_FIELD_HEALTH).saturating_sub(r.damage);
            p.fields.set(UNIT_FIELD_HEALTH, health);
            if health == 0 {
                // Player died: combat ends on both sides.
                if let Some(t) = p.combat.target.take() {
                    let g = p.guid;
                    self.send_to_viewers(g, &attack_stop(g, t));
                }
                self.kill_player(account);
                self.evade(index);
                changed_creatures.insert(index);
            }
            if r.damage != 0 && health > 0 {
                self.pushback_on_damage(account, attacker.guid);
            }
            let packet = Packet::new(op::SMSG_ATTACKERSTATEUPDATE, melee::attacker_state_update(attacker.guid, victim.guid, &r));
            self.send_to_viewers(attacker.guid, &packet);
        }

        changed_creatures.extend(std::mem::take(&mut self.pending_values));
        if self.creatures.release_respawns(now) {
            self.refresh_views();
        }
        self.flush_values(&changed_creatures);
    }

    /** @brief A creature's aura on a player (`CastSpell(victim, spell, true)` with an aura effect): fields,
     * aura packets and, for speed auras, the new forced speeds. */
    pub(super) fn apply_creature_aura(&mut self, account: u32, caster: u64, spell: u32) {
        self.apply_creature_aura_bp(account, caster, spell, [None; 3]);
    }

    /** @brief `apply_creature_aura` with base points; the amounts roll at the creature's level
     * (`CalculateSpellDamage` of the caster). */
    pub(super) fn apply_creature_aura_bp(&mut self, account: u32, caster: u64, spell: u32, bp: [Option<i32>; 3]) {
        let game = &self.game;
        let ad = tw_game::aura::AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        let level = self.creatures.index_of(caster).and_then(|i| self.creatures.unit(i)).map(|c| c.fields.get(UNIT_FIELD_LEVEL));
        let mut amounts = [None; 3];
        if let (Some(level), Some(s)) = (level, game.spells.get(spell)) {
            let roller = tw_game::aura::UnitAuras::new(caster, level, false);
            let rng = &mut self.rng;
            for (i, a) in amounts.iter_mut().enumerate() {
                if tw_game::spell::is_effect_applies_aura(s.effect[i]) {
                    *a = Some(roller.effect_value_roll(&ad, s, i, bp[i], &mut |lo, hi| rng.irand(lo, hi)));
                }
            }
        }
        let Some(p) = self.sessions.get_mut(&account).and_then(|s| s.player.as_mut()) else { return };
        if !p.auras.add_from_caster(&ad, spell, caster, amounts, None, None) {
            return;
        }
        tw_world::login_state::sync_auras(game, &mut p.auras, &mut p.stats, &mut p.fields);
        let mut out: Vec<Packet> = p.auras.packets.drain(..).map(|(o, b)| Packet::new(o, b)).collect();
        if game.spells.get(spell).is_some_and(|s| s.has_aura(tw_game::defines::aura::SPELL_AURA_MOD_DECREASE_SPEED)) {
            out.extend(self.send_speeds(account));
        }
        if let Some(s) = self.sessions.get_mut(&account) {
            s.outbox.extend(out);
        }
    }

    /** @brief `AddComboPoints` (capped at 5; a new target starts over) and the combo target field. */
    pub(super) fn add_combo_points(&mut self, account: u32, target: u64, count: u8) {
        let Some(p) = self.player_mut(account) else { return };
        if p.combat.combo_target == target {
            p.combat.combo_points = (p.combat.combo_points + count).min(5);
        } else {
            p.combat.combo_target = target;
            p.combat.combo_points = count.min(5);
        }
        p.fields.set(PLAYER_FIELD_COMBO_TARGET, target as u32);
        p.fields.set(PLAYER_FIELD_COMBO_TARGET + 1, (target >> 32) as u32);
        let b = p.fields.get(PLAYER_FIELD_BYTES);
        p.fields.set(PLAYER_FIELD_BYTES, (b & !0xFF00) | (u32::from(p.combat.combo_points) << 8));
    }

    /** @brief `ClearComboPoints`: points to 0 (the target field keeps its value, as in C++). */
    pub(super) fn clear_combo_points(&mut self, account: u32) {
        let Some(p) = self.player_mut(account) else { return };
        if p.combat.combo_target == 0 {
            return;
        }
        p.combat.combo_points = 0;
        let b = p.fields.get(PLAYER_FIELD_BYTES);
        p.fields.set(PLAYER_FIELD_BYTES, b & !0xFF00);
        p.combat.combo_target = 0;
    }

    /** @brief AURA_STATE_DEFENSE on with its 4 s reactive timer. */
    fn set_defense_state(&mut self, account: u32) {
        let game = &self.game;
        let Some(p) = self.sessions.get_mut(&account).and_then(|s| s.player.as_mut()) else { return };
        let ad = tw_game::aura::AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        p.auras.modify_aura_state(&ad, 1, true);
        p.combat.reactive_defense = 4000;
        tw_world::login_state::sync_auras(game, &mut p.auras, &mut p.stats, &mut p.fields);
        p.auras.packets.clear();
    }

    /** @brief `RewardRage` for a rage user: dealt (`attacker`) or taken damage, `ModifyPower` capped at max. */
    pub(super) fn reward_rage(&mut self, account: u32, damage: u32, attacker: bool) {
        let rate = self.combat_rates.rage_income;
        let Some(p) = self.player_mut(account) else { return };
        if (p.fields.get(UNIT_FIELD_BYTES_0) >> 24) != POWER_RAGE {
            return;
        }
        let level = p.fields.get(UNIT_FIELD_LEVEL);
        let add = tw_game::swing::reward_rage(level, damage, attacker, rate);
        let index = UNIT_FIELD_POWER1 + POWER_RAGE as u16;
        let max = p.fields.get(UNIT_FIELD_MAXPOWER1 + POWER_RAGE as u16);
        let rage = (p.fields.get(index) as i64 + add as i64).clamp(0, max as i64) as u32;
        p.fields.set(index, rage);
    }

    /**
     * @brief `Player::UpdateCombatSkills` with its roll: weapon skill as attacker, defense as victim, never in
     * feral or tree form for weapons; a gain updates the skill field and the crit or defense percentages.
     */
    fn update_combat_skills(&mut self, account: u32, att: usize, defence: bool, mob_level: u32) {
        let rates = self.combat_rates;
        let game = &self.game;
        let rng = &mut self.rng;
        let Some(p) = self.sessions.get_mut(&account).and_then(|s| s.player.as_mut()) else { return };
        if !defence && p.stats.blocks_weapon_skill_gain() {
            return;
        }
        let skill = if defence { Some(SKILL_DEFENSE) } else { p.stats.weapon_skill_id(&Fs(&p.fields), att) };
        let value = skill.and_then(|s| p.stats.skills.get(&s)).map_or(0, |e| u32::from(e.0));
        let gain = tw_game::swing::SkillGain {
            defence,
            player_level: p.fields.get(UNIT_FIELD_LEVEL),
            value,
            mob_level,
            intellect: p.fields.get(UNIT_FIELD_STAT0 + 3) as f32,
        };
        let Some(chance) = tw_game::swing::combat_skill_chance(&gain) else { return };
        if !roll_chance_f(rng, chance) {
            return;
        }
        let Some(skill) = skill else { return };
        let step = if defence { rates.skill_gain_defense } else { rates.skill_gain_weapon };
        if !update_skill(&mut p.fields, &mut p.stats, skill, step) {
            return;
        }
        p.combat.skill_ups.insert(skill);
        let mut fs = FsMut(&mut p.fields);
        if defence {
            p.stats.update_defense_bonuses(&mut fs);
        } else {
            p.stats.update_crit_percentages(&mut fs);
        }
        let _ = game;
    }

    /**
     * @brief The random durability loss of a hit (`DurabilityLossChance.Damage`): C++ draws the chance and the
     * slot; losing durability waits for the inventory (M6), the draws keep the random stream in step.
     */
    fn durability_roll(&mut self) {
        if roll_chance_f(&mut self.rng, self.combat_rates.durability_loss_damage) {
            let _slot = self.rng.urand(0, EQUIPMENT_SLOT_END - 1);
        }
    }

    /** @brief Saves the skills raised in combat (`_SaveSkills` for changed rows). */
    pub(super) fn save_skill_ups(&self, p: &InWorld) -> Result<(), String> {
        use tw_db::mysql::prelude::Queryable;
        if p.combat.skill_ups.is_empty() {
            return Ok(());
        }
        let mut c = self.chars.get_conn().map_err(|e| e.to_string())?;
        for &skill in &p.combat.skill_ups {
            let Some(&(value, max, _)) = p.stats.skills.get(&skill) else { continue };
            c.exec_drop(
                "UPDATE character_skills SET value = ?, max = ? WHERE guid = ? AND skill = ?",
                (value, max, p.guid as u32, skill),
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /** @brief `AttackStart` of a creature on a player: fight state, combat flag, target, SMSG_ATTACKSTART; the
     * threat area is around where the creature stands now. */
    pub(super) fn creature_attack_start(&mut self, index: usize, target: u64, now: i64) {
        self.creature_attack_start_with(index, target, now, false);
        self.call_assistance(index, target);
    }

    /** @brief `AttackStart` of a creature answering an assistance call (`SetNoCallAssistance(true)`). */
    pub(super) fn creature_attack_start_assisting(&mut self, index: usize, target: u64, now: i64) {
        self.creature_attack_start_with(index, target, now, true);
    }

    /** @brief `AttackStart` without the assistance call; `called_assist` survives a target switch. */
    fn creature_attack_start_with(&mut self, index: usize, target: u64, now: i64, assisting: bool) {
        let ms = self.world_ms();
        let guid = tw_world::creature::CreatureData::full_guid(self.creatures.spawn(index));
        if super::proc::trace_procs() {
            eprintln!("mangosd-rs: creature {index} ({guid:#x}) attacks {target:#x}");
        }
        let Some(c) = self.creatures.unit_mut(index) else { return };
        let start = c.position(ms);
        let called_assist = assisting || c.fight.is_some_and(|f| f.called_assist);
        let hate_seq = match c.fight {
            Some(f) if f.target == target => f.hate_seq,
            _ => {
                self.hate_seq += 1;
                self.hate_seq
            }
        };
        let Some(c) = self.creatures.unit_mut(index) else { return };
        c.fight = Some(Fight {
            hate_seq,
            called_assist,
            target,
            recalc: true,
            need_path: true,
            combat_start: [start[0], start[1], start[2]],
            leash_ext: now,
            reachable: true,
            ..Default::default()
        });
        let flags = c.fields.get(UNIT_FIELD_FLAGS) | UNIT_FLAG_IN_COMBAT;
        c.fields.set(UNIT_FIELD_FLAGS, flags);
        c.fields.set(UNIT_FIELD_TARGET, target as u32);
        c.fields.set(UNIT_FIELD_TARGET + 1, (target >> 32) as u32);
        self.pending_values.insert(index);
        self.send_to_viewers(guid, &attack_start(guid, target));
    }

    /**
     * @brief `AggressorAI::MoveInLineOfSight` for every living player and the creatures it sees: an idle,
     * hostile creature within its attack distance (aggro radius by level difference), at most 3 yards
     * above or below, with line of sight, attacks.
     */
    pub(super) fn update_aggro(&mut self) {
        let now = unix_now();
        let ms = self.world_ms();
        let mut starts: Vec<(usize, u64)> = Vec::new();
        for s in self.sessions.values() {
            let Some(p) = &s.player else { continue };
            if p.combat.dead || p.death.phase != super::death::Phase::Alive || p.death.teleport.is_some() {
                continue;
            }
            let p_pos = [p.movement.pos[0], p.movement.pos[1], p.movement.pos[2]];
            let p_level = p.fields.get(UNIT_FIELD_LEVEL) as i32;
            let p_faction = p.fields.get(UNIT_FIELD_FACTIONTEMPLATE);
            let p_flags = p.fields.get(UNIT_FIELD_FLAGS);
            // IsTargetable(forAttack) of the player.
            if p_flags & (0x0200_0000 | 0x2 | 0x0010_0000 | 0x0001_0000 | 0x200) != 0 {
                continue;
            }
            for &g in &p.visible {
                let Some(index) = self.creatures.index_of(g) else { continue };
                if starts.iter().any(|&(i, _)| i == index) {
                    continue;
                }
                let Some(c) = self.creatures.unit(index) else { continue };
                // Busy, dead, or running home after an evade.
                if c.fight.is_some() || c.died_at.is_some() || c.waiting || c.motion.as_ref().is_some_and(|m| m.facing.is_some()) {
                    continue;
                }
                let Some(t) = self.creatures.data().template(c.entry) else { continue };
                let flags = c.fields.get(UNIT_FIELD_FLAGS);
                // CanInitiateAttack.
                if flags & (0x2 | 0x0200_0000 | 0x200) != 0 || t.flags_extra & 0x2 != 0 {
                    continue;
                }
                if !self.factions_hostile(c.fields.get(UNIT_FIELD_FACTIONTEMPLATE), p_faction) {
                    continue;
                }
                // Idle creatures stand where their last move ended.
                let c_pos = [c.pos[0], c.pos[1], c.pos[2]];
                if t.inhabit_type & 4 == 0 && (c_pos[2] - p_pos[2]).abs() > 3.0 {
                    continue;
                }
                // GetAttackDistance: detection range minus the level difference (capped at 25 under), at least 5.
                let diff = (p_level - c.fields.get(UNIT_FIELD_LEVEL) as i32).max(-25);
                let detection = t.detection_range;
                if detection < 1.0 {
                    continue;
                }
                let radius = (detection - diff as f32).max(detection.min(5.0));
                if dist(c_pos, p_pos) > radius {
                    continue;
                }
                starts.push((index, p.guid));
            }
        }
        for (index, target) in starts {
            let map = self.creatures.spawn(index).map;
            let Some(c_pos) = self.creatures.unit_mut(index).map(|c| c.position(ms)) else { continue };
            let Some(p_pos) = self
                .sessions
                .values()
                .filter_map(|s| s.player.as_ref())
                .find(|p| p.guid == target)
                .map(|p| [p.movement.pos[0], p.movement.pos[1], p.movement.pos[2]])
            else {
                continue;
            };
            let c3 = [c_pos[0], c_pos[1], c_pos[2]];
            let terrain = terrain_around(&mut self.terrain, &self.data_dir, map, &[c3, p_pos]);
            if !los(terrain, c3, p_pos) {
                continue;
            }
            self.creature_attack_start(index, target, now);
        }
    }

    /** @brief `FactionTemplateEntry::IsHostileTo` (enemy and friend faction lists, then the masks). */
    pub(super) fn factions_hostile(&self, a: u32, b: u32) -> bool {
        let (Some(fa), Some(fb)) = (self.faction_templates.get(&a), self.faction_templates.get(&b)) else { return false };
        if fb.faction != 0 {
            if fa.enemies.contains(&fb.faction) {
                return true;
            }
            if fa.friends.contains(&fb.faction) {
                return false;
            }
        }
        fa.hostile_mask & fb.our_mask != 0
    }

    /** @brief `FactionTemplateEntry::IsFriendlyTo` (template level; player reputation ranks are not ported). */
    pub(super) fn factions_friendly(&self, a: u32, b: u32) -> bool {
        let (Some(fa), Some(fb)) = (self.faction_templates.get(&a), self.faction_templates.get(&b)) else { return false };
        if fb.faction != 0 {
            if fa.enemies.contains(&fb.faction) {
                return false;
            }
            if fa.friends.contains(&fb.faction) {
                return true;
            }
        }
        fa.friendly_mask & fb.our_mask != 0 || fa.our_mask & fb.friendly_mask != 0
    }

    /** @brief A creature gives up: full health, out of combat, no target. */
    pub(super) fn evade(&mut self, index: usize) {
        let guid = tw_world::creature::CreatureData::full_guid(self.creatures.spawn(index));
        let Some(c) = self.creatures.unit_mut(index) else { return };
        let Some(fight) = c.fight.take() else { return };
        let max = c.fields.get(UNIT_FIELD_MAXHEALTH);
        c.fields.set(UNIT_FIELD_HEALTH, max);
        let flags = c.fields.get(UNIT_FIELD_FLAGS) & !UNIT_FLAG_IN_COMBAT;
        c.fields.set(UNIT_FIELD_FLAGS, flags);
        c.fields.set(UNIT_FIELD_TARGET, 0);
        c.fields.set(UNIT_FIELD_TARGET + 1, 0);
        self.send_to_viewers(guid, &attack_stop(guid, fight.target));
        // HomeMovementGenerator: a forced path to the spawn point, or a teleport when there is none.
        let home = self.creatures.spawn(index).pos;
        let path = self.path_to(index, [home[0], home[1], home[2]], true);
        if path.path_type() & path_type::NORMAL != 0 {
            self.move_along(index, path.points().to_vec(), Some(home[3]));
        } else {
            self.stop_moving(index);
            if let Some(c) = self.creatures.unit_mut(index) {
                c.pos = home;
            }
            self.spline_id = self.spline_id.wrapping_add(1);
            self.send_to_viewers(guid, &launch_packet(monster_stop(guid, [home[0], home[1], home[2]], self.spline_id)));
        }
    }

    /** @brief A creature died to `killer`'s blow: dead flags, combat over, kill XP. */
    pub(super) fn creature_died(&mut self, index: usize, killer: u32, now: i64) {
        let guid = tw_world::creature::CreatureData::full_guid(self.creatures.spawn(index));
        self.stop_moving(index);
        let (level, entry) = {
            let Some(c) = self.creatures.unit_mut(index) else { return };
            c.died_at = Some(now);
            c.fight = None;
            let flags = c.fields.get(UNIT_FIELD_FLAGS) & !UNIT_FLAG_IN_COMBAT;
            c.fields.set(UNIT_FIELD_FLAGS, flags);
            c.fields.set(UNIT_DYNAMIC_FLAGS, c.fields.get(UNIT_DYNAMIC_FLAGS) | UNIT_DYNFLAG_DEAD);
            c.fields.set(UNIT_FIELD_TARGET, 0);
            c.fields.set(UNIT_FIELD_TARGET + 1, 0);
            (c.fields.get(UNIT_FIELD_LEVEL), c.entry)
        };
        self.creature_auras_on_death(index);
        // Unit::Kill fills the loot before the kill reward.
        self.make_corpse_loot(index, killer, now);
        let elite = self.creatures.data().template(entry).is_some_and(|t| t.rank != 0 && t.rank != 4);
        let mult = self.creatures.data().xp_multiplier.get(&entry).copied().unwrap_or(1.0);
        let Some(p) = self.player_mut(killer) else { return };
        if let Some(t) = p.combat.target.take() {
            let g = p.guid;
            self.send_to_viewers(g, &attack_stop(g, t));
        }
        let p = self.player_mut(killer).expect("player");
        let player_level = p.fields.get(UNIT_FIELD_LEVEL);
        let xp = tw_game::xp::gain(player_level, level, elite, mult, 1.0, 1.0);
        if xp > 0 && player_level < 60 {
            self.give_xp(killer, xp, guid);
        }
    }

    /** @brief `Player::GiveXP` for a kill: rested bonus, log packet, level ups. */
    fn give_xp(&mut self, account: u32, xp: u32, victim: u64) {
        let Some(p) = self.player_mut(account) else { return };
        // GetXPRestBonus: at most half the kill XP from the rested pool.
        let rest = p.fields.get(PLAYER_REST_STATE_EXPERIENCE);
        let rested = rest.min(xp * 50 / 100);
        if rested > 0 {
            p.fields.set(PLAYER_REST_STATE_EXPERIENCE, rest - rested);
        }
        let mut w = Writer::new();
        w.u64(victim).u32(xp + rested).u8(0).u32(xp).f32(1.0);
        let log = Packet::new(op::SMSG_LOG_XPGAIN, w.into_bytes());
        let mut new_xp = p.fields.get(PLAYER_XP) + xp + rested;
        let mut level = p.fields.get(UNIT_FIELD_LEVEL);
        let mut next = p.fields.get(PLAYER_NEXT_LEVEL_XP);
        let mut levels = 0;
        while new_xp >= next && level < 60 && next > 0 {
            new_xp -= next;
            level += 1;
            levels += 1;
            next = self.player_data.xp_for_level(level);
        }
        let p = self.player_mut(account).expect("player");
        p.fields.set(PLAYER_XP, new_xp);
        let guid = p.guid;
        if let Some(s) = self.sessions.get_mut(&account) {
            s.outbox.push(log);
        }
        if levels > 0 {
            self.level_up(account, guid, level, new_xp);
        }
    }

    /** @brief `GiveLevel`: saves level and XP, rebuilds the player as LoadFromDB would at the new level (stats,
     * skills, auras), sends SMSG_LEVELUP_INFO and refills health and mana. */
    fn level_up(&mut self, account: u32, guid: u64, level: u32, xp: u32) {
        let low = guid as u32;
        let old = self.sessions[&account].player.as_ref().map(|p| p.fields.clone());
        if let Err(e) = self.chars.get_conn().and_then(|mut c| {
            use tw_db::mysql::prelude::Queryable;
            c.exec_drop("UPDATE characters SET level = ?, xp = ? WHERE guid = ?", (level, xp, low))
        }) {
            eprintln!("mangosd-rs: level up of {low}: {e}");
            return;
        }
        let loaded = {
            let ld = tw_world::login_state::LoginData {
                game: &self.game,
                player: &self.player_data,
                items: &self.items,
                quests: &self.quests,
            };
            let Ok(mut conn) = self.chars.get_conn() else { return };
            match tw_world::login_state::LoadedPlayer::load(&ld, &self.chars, &mut conn, low, unix_now()) {
                Ok(l) => l,
                Err(e) => {
                    eprintln!("mangosd-rs: reload of {low} after level up: {e}");
                    return;
                }
            }
        };
        let Some(p) = self.player_mut(account) else { return };
        let mut fields = loaded.fields;
        let max_health = fields.get(UNIT_FIELD_MAXHEALTH);
        fields.set(UNIT_FIELD_HEALTH, max_health);
        let max_mana = fields.get(UNIT_FIELD_MAXPOWER1);
        fields.set(UNIT_FIELD_POWER1, max_mana);
        // Keep the mirror of what the client already has, so only differences go out.
        if let Some(old) = &old {
            fields.adopt_mirror(old);
        }
        let mut w = Writer::new();
        let old_f = old.as_ref().unwrap_or(&fields);
        w.u32(level)
            .u32(fields.get(UNIT_FIELD_MAXHEALTH).saturating_sub(old_f.get(UNIT_FIELD_MAXHEALTH)))
            .u32(fields.get(UNIT_FIELD_MAXPOWER1).saturating_sub(old_f.get(UNIT_FIELD_MAXPOWER1)))
            .u32(0)
            .u32(0)
            .u32(0)
            .u32(0);
        for s in 0..5u16 {
            w.u32(fields.get(UNIT_FIELD_STAT0 + s).saturating_sub(old_f.get(UNIT_FIELD_STAT0 + s)));
        }
        p.fields = fields;
        p.stats = loaded.stats;
        p.book = loaded.book;
        if let Some(s) = self.sessions.get_mut(&account) {
            s.outbox.push(Packet::new(op::SMSG_LEVELUP_INFO, w.into_bytes()));
        }
    }

    /** @brief Forces every player's view to be recomputed (spawns appeared or vanished). */
    pub(super) fn refresh_views(&mut self) {
        for s in self.sessions.values_mut() {
            if let Some(p) = s.player.as_mut() {
                p.seen_from = None;
            }
        }
    }

    /** @brief Values updates of changed creatures and players to the clients that see them. */
    fn flush_values(&mut self, creatures: &BTreeSet<usize>) {
        let mut updates: Vec<(u64, Vec<u8>, Vec<u8>)> = Vec::new(); // guid, block for others, block for self
        for &i in creatures {
            let guid = tw_world::creature::CreatureData::full_guid(self.creatures.spawn(i));
            let Some(c) = self.creatures.unit_mut(i) else { continue };
            if c.fields.changed().next().is_none() {
                continue;
            }
            let v = c.fields.update_values(Viewer { is_self: false, game_master: false }, false, &NoRewrite);
            let mut w = Writer::new();
            Block::Values { guid, values: v }.write(&mut w);
            let b = w.into_bytes();
            updates.push((guid, b.clone(), b));
            c.fields.sync_mirror();
        }
        for s in self.sessions.values_mut() {
            let Some(p) = s.player.as_mut() else { continue };
            if p.fields.changed().next().is_none() {
                continue;
            }
            let others = p.fields.update_values(Viewer { is_self: false, game_master: false }, false, &NoRewrite);
            let me = p.fields.update_values(Viewer { is_self: true, game_master: false }, false, &NoRewrite);
            let (mut wo, mut ws) = (Writer::new(), Writer::new());
            Block::Values { guid: p.guid, values: others }.write(&mut wo);
            Block::Values { guid: p.guid, values: me }.write(&mut ws);
            updates.push((p.guid, wo.into_bytes(), ws.into_bytes()));
            p.fields.sync_mirror();
        }
        for (guid, others, me) in updates {
            for s in self.sessions.values_mut() {
                let Some(p) = &s.player else { continue };
                let block = if p.guid == guid {
                    me.clone()
                } else if p.visible.contains(&guid) {
                    others.clone()
                } else {
                    continue;
                };
                let mut data = UpdateData::default();
                data.add_block(block);
                s.outbox.push(data.packet(false));
            }
        }
    }
}
