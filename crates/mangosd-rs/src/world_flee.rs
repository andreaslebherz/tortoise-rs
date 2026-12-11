/*!
 * @brief Loss of control on creatures: `FearMovementGenerator<Creature>` (untimed, as fear auras start it), the
 * `ModConfuseSpell` begin and end around it (UNIT_FLAG_FLEEING, target cleared, chase restored) and root.
 * Not yet: confuse movement (`MoveConfused`), timed fleeing (low-health flee), dynamic line of sight cuts,
 * transports.
 */

use tw_data::pathfind::{PathInfo, nav, path_type};
use tw_game::defines::aura::{SPELL_AURA_MOD_FEAR, SPELL_AURA_MOD_ROOT, SPELL_AURA_MOD_STUN, SPELL_AURA_PREVENTS_FLEEING};
use tw_proto::update_fields::unit::*;

use super::combat::{bounding, dist, terrain_around};
use super::proc::ProcSide;
use super::*;
use crate::creatures::Flee;

/** @brief `UNIT_FLAG_FLEEING`. */
const UNIT_FLAG_FLEEING: u32 = 0x0080_0000;
/** @brief `DEFAULT_INIT_FLEE_TIME`. */
const DEFAULT_INIT_FLEE_TIME: i32 = 2000;
/** @brief `DEFAULT_INIT_FLEE_DIST`. */
const DEFAULT_INIT_FLEE_DIST: f32 = 28.0;
/** @brief `PATH_LENGTH_LIMIT`. */
const PATH_LENGTH_LIMIT: f32 = 45.0;
/** @brief `MAX_DIST_BYPASS_INIT`. */
const MAX_DIST_BYPASS_INIT: f32 = 28.0;
/** @brief `POST_INIT_RADIUS`. */
const POST_INIT_RADIUS: f32 = 20.0;
/** @brief `REACHABLE_RADIUS`. */
const REACHABLE_RADIUS: f32 = 5.0;
/** @brief `INIT_FLEE_ANGLE_MULT`. */
const INIT_FLEE_ANGLE_MULT: f32 = 0.95;
/** @brief `NEXT_CHECK_TIME_LOWER_BOUND`. */
const NEXT_CHECK_LOW: u32 = 200;
/** @brief `NEXT_CHECK_TIME_UPPER_BOUND`. */
const NEXT_CHECK_HIGH: u32 = 500;

/** @brief Control auras on a creature this tick. */
#[derive(Clone, Copy, Default)]
pub struct Control {
    pub stunned: bool,
    pub rooted: bool,
    /** @brief Caster of the fear aura, when feared and not immune to fleeing. */
    pub fear_caster: Option<u64>,
}

/** @brief `Position::GetAngle`: direction from `a` to `b` in [0, 2 pi). */
fn angle_to(a: [f32; 3], b: [f32; 3]) -> f32 {
    let ang = (b[1] - a[1]).atan2(b[0] - a[0]);
    if ang >= 0.0 { ang } else { 2.0 * std::f32::consts::PI + ang }
}

impl World {
    /** @brief Stun, root and fear auras of creature `index`. */
    pub(super) fn creature_control(&self, index: usize) -> Control {
        let mut c = Control::default();
        let Some(ua) = self.creatures.unit(index).and_then(|u| u.auras.as_ref()) else { return c };
        let mut prevents = false;
        for h in &ua.holders {
            for a in h.auras.iter().flatten() {
                match a.aura_type {
                    SPELL_AURA_MOD_STUN => c.stunned = true,
                    SPELL_AURA_MOD_ROOT => c.rooted = true,
                    SPELL_AURA_MOD_FEAR => c.fear_caster = c.fear_caster.or(Some(h.caster)),
                    SPELL_AURA_PREVENTS_FLEEING => prevents = true,
                    _ => {}
                }
            }
        }
        if prevents {
            c.fear_caster = None;
        }
        c
    }

    /**
     * @brief Fear of creature `index` for this tick: starts or ends the generator as the aura comes or goes
     * (`ModConfuseSpell`) and runs `Update`. True while the creature flees (no chase, no swing).
     */
    pub(super) fn update_creature_fear(&mut self, index: usize, control: Control, dt: i32) -> bool {
        let fleeing = self.creatures.unit(index).is_some_and(|c| c.flee.is_some());
        match (control.fear_caster, fleeing) {
            (Some(fright), false) => self.fear_start(index, fright, control),
            (None, true) => {
                self.fear_end(index);
                return false;
            }
            (None, false) => return false,
            (Some(_), true) => self.fear_update(index, control, dt),
        }
        true
    }

    /** @brief `ModConfuseSpell(apply)` + `FearMovementGenerator::Initialize`. */
    fn fear_start(&mut self, index: usize, fright: u64, control: Control) {
        let Some(c) = self.creatures.unit_mut(index) else { return };
        c.flee = Some(Flee { fright, next_check_ms: 0, initial_ms: DEFAULT_INIT_FLEE_TIME, time_init_done: false, point_init_done: false });
        let flags = c.fields.get(UNIT_FIELD_FLAGS) | UNIT_FLAG_FLEEING;
        c.fields.set(UNIT_FIELD_FLAGS, flags);
        c.fields.set(UNIT_FIELD_TARGET, 0);
        c.fields.set(UNIT_FIELD_TARGET + 1, 0);
        self.pending_values.insert(index);
        self.stop_moving(index);
        self.fear_set_target_location(index, control);
    }

    /** @brief `ModConfuseSpell(remove)`: flag off, the generator cleared, back to the victim with a fresh chase. */
    fn fear_end(&mut self, index: usize) {
        let Some(c) = self.creatures.unit_mut(index) else { return };
        c.flee = None;
        let flags = c.fields.get(UNIT_FIELD_FLAGS) & !UNIT_FLAG_FLEEING;
        c.fields.set(UNIT_FIELD_FLAGS, flags);
        if let Some(f) = &mut c.fight {
            f.recalc = true;
            f.need_path = true;
            f.chase_check_ms = 0;
            let t = f.target;
            c.fields.set(UNIT_FIELD_TARGET, t as u32);
            c.fields.set(UNIT_FIELD_TARGET + 1, (t >> 32) as u32);
        }
        self.pending_values.insert(index);
    }

    /** @brief `FearMovementGenerator::Update`. */
    fn fear_update(&mut self, index: usize, control: Control, dt: i32) {
        if control.stunned {
            return;
        }
        let ms = self.world_ms();
        let Some(flee) = self.creatures.unit(index).and_then(|c| c.flee) else { return };
        let mut flee = flee;
        if !flee.time_init_done
            && let Some((fp, fb)) = self.unit_pos_bounding(flee.fright)
        {
            let c = self.creatures.unit_mut(index).expect("creature");
            let at = c.position(ms);
            let d = (dist(fp, [at[0], at[1], at[2]]) - fb - bounding(&c.fields)).max(0.0);
            if d > MAX_DIST_BYPASS_INIT {
                flee.initial_ms = (flee.initial_ms as f32 * self.rng.frand(0.0, 1.0)) as i32;
            }
            flee.time_init_done = true;
        }
        flee.next_check_ms -= dt;
        flee.initial_ms -= dt;
        let moving = self.creatures.unit_mut(index).is_some_and(|c| c.moving(ms));
        if let Some(c) = self.creatures.unit_mut(index) {
            c.flee = Some(flee);
        }
        if flee.next_check_ms <= 0 && !moving {
            self.fear_set_target_location(index, control);
        }
    }

    /** @brief Position and bounding radius of a unit by GUID. */
    fn unit_pos_bounding(&mut self, guid: u64) -> Option<([f32; 3], f32)> {
        let ms = self.world_ms();
        match self.side_of(guid)? {
            ProcSide::Player(a) => self.player(a).map(|p| ([p.movement.pos[0], p.movement.pos[1], p.movement.pos[2]], bounding(&p.fields))),
            ProcSide::Creature(i) => self.creatures.unit_mut(i).map(|c| {
                let p = c.position(ms);
                ([p[0], p[1], p[2]], bounding(&c.fields))
            }),
        }
    }

    /** @brief `FearMovementGenerator::_setTargetLocation`: pick a point, path to it (45 yd limit), run. */
    fn fear_set_target_location(&mut self, index: usize, control: Control) {
        if control.stunned || control.rooted {
            return;
        }
        let Some(dest) = self.fear_get_point(index) else { return };
        let path = self.path_with(index, dest, false, |p: &mut PathInfo| {
            p.exclude_steep_slopes();
            p.set_path_length_limit(PATH_LENGTH_LIMIT);
        });
        if path.path_type() & path_type::NOPATH != 0 {
            let wait = self.rng.urand(1000, 1500) as i32;
            if let Some(f) = self.creatures.unit_mut(index).and_then(|c| c.flee.as_mut()) {
                f.next_check_ms = wait;
            }
            return;
        }
        self.move_along(index, path.points().to_vec(), None);
        let travel = self.creatures.unit(index).and_then(|c| c.motion.as_ref()).map_or(0, |m| m.duration()) as i32;
        let wait = travel + self.rng.urand(NEXT_CHECK_LOW, NEXT_CHECK_HIGH) as i32;
        if let Some(f) = self.creatures.unit_mut(index).and_then(|c| c.flee.as_mut()) {
            f.next_check_ms = wait;
        }
    }

    /** @brief `FearMovementGenerator::_getPoint`: away from the fright first, then random around. */
    fn fear_get_point(&mut self, index: usize) -> Option<[f32; 3]> {
        use std::f32::consts::PI;
        let ms = self.world_ms();
        let flee = self.creatures.unit(index)?.flee?;
        let at4 = self.creatures.unit_mut(index)?.position(ms);
        let at = [at4[0], at4[1], at4[2]];
        let (target_dist, target_angle);
        if flee.initial_ms > 0 {
            if flee.point_init_done {
                return None;
            }
            let own_bounding = self.creatures.unit(index).map_or(0.0, |c| bounding(&c.fields));
            let source_angle = match self.unit_pos_bounding(flee.fright) {
                Some((fp, fb)) if (dist(fp, at) - fb - own_bounding).max(0.0) > 0.5 => angle_to(fp, at),
                _ => self.rng.frand(0.0, 2.0 * PI),
            };
            target_dist = self.rng.frand(0.8, 1.3) * DEFAULT_INIT_FLEE_DIST;
            target_angle = source_angle + self.rng.frand(-PI * INIT_FLEE_ANGLE_MULT, PI * INIT_FLEE_ANGLE_MULT);
            if let Some(f) = self.creatures.unit_mut(index).and_then(|c| c.flee.as_mut()) {
                f.point_init_done = true;
            }
        } else {
            target_dist = self.rng.frand(0.6, 1.2) * POST_INIT_RADIUS;
            target_angle = self.rng.frand(0.0, 2.0 * PI);
        }
        let want = [at[0] + target_dist * target_angle.cos(), at[1] + target_dist * target_angle.sin(), at[2]];
        if !tw_data::terrain_info::valid_map_coord(want[0], want[1], want[2]) {
            return None;
        }
        let map = self.creatures.spawn(index).map;
        let terrain = terrain_around(&mut self.terrain, &self.data_dir, map, &[at, want])?;
        let hit = terrain.walk_hit_position(at, want, nav::WATER | nav::GROUND, 20.0, true).unwrap_or(at);
        let rng = &mut self.rng;
        terrain.walk_random_position(hit, REACHABLE_RADIUS, 0xF, &mut || rng.rand_norm())
    }
}
