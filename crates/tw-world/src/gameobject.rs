/*!
 * @brief Game objects standing in the world (doors, chests, signs, mailboxes): spawns, templates and the
 * fields `GameObject::LoadFromDB` / `Create` give them, plus the visibility rules of
 * `GameObject::IsVisibleForInState` for a living, non-GM player.
 */

use std::collections::{BTreeSet, HashMap};

use tw_db::mysql::prelude::Queryable;
use tw_db::mysql::{Pool, Row};
use tw_kernel::fields::{Fields, type_id};
use tw_proto::update_fields::{game_object as go, object};

/** @brief `HIGHGUID_GAMEOBJECT`. */
pub const HIGHGUID_GAMEOBJECT: u64 = 0xF110;
/** @brief `TYPEMASK_OBJECT | TYPEMASK_GAMEOBJECT`. */
const GO_TYPE_MASK: u32 = 0x21;
/** @brief `SPAWN_FLAG_DISABLED`. */
const SPAWN_FLAG_DISABLED: u32 = 0x02;
/** @brief `GO_FLAG_TRANSPORT`, `GO_FLAG_NODESPAWN`. */
const GO_FLAG_TRANSPORT: u32 = 0x08;
const GO_FLAG_NODESPAWN: u32 = 0x20;
/** @brief `DEFAULT_WORLD_OBJECT_SIZE`: the bounding radius of every game object in this client. */
pub const GO_BOUNDING_RADIUS: f32 = 0.389;
/** @brief `VISIBILITY_DISTANCE_LARGE` and `MAX_VISIBILITY_DISTANCE` (`SIZE_OF_GRIDS`). */
const VISIBILITY_DISTANCE_LARGE: f32 = 200.0;
const MAX_VISIBILITY_DISTANCE: f32 = 533.333_3;

/** @brief Game object types (`GameobjectTypes`) whose template data the rules below read. */
mod kind {
    pub const DOOR: u32 = 0;
    pub const BUTTON: u32 = 1;
    pub const QUESTGIVER: u32 = 2;
    pub const CHEST: u32 = 3;
    pub const GENERIC: u32 = 5;
    pub const TRAP: u32 = 6;
    pub const SPELL_FOCUS: u32 = 8;
    pub const GOOBER: u32 = 10;
    pub const TRANSPORT: u32 = 11;
    pub const SPELLCASTER: u32 = 22;
    pub const FLAGSTAND: u32 = 24;
    pub const FLAGDROP: u32 = 26;
    pub const CAPTURE_POINT: u32 = 29;
    pub const AURA_GENERATOR: u32 = 30;
}

/** @brief The `gameobject_template` columns M4 uses. */
#[derive(Clone, Debug, Default)]
pub struct GameObjectTemplate {
    pub entry: u32,
    pub kind: u32,
    pub display_id: u32,
    pub name: String,
    pub faction: u32,
    pub flags: u32,
    pub size: f32,
    pub data: [u32; 24],
    pub phase_quest_id: u32,
}

impl GameObjectTemplate {
    /** @brief `GetDespawnPossibility`: whether the object may despawn at all. */
    fn despawn_possible(&self) -> bool {
        let d = &self.data;
        match self.kind {
            kind::DOOR => d[3] != 0,
            kind::BUTTON => d[4] != 0,
            kind::QUESTGIVER => d[5] != 0,
            kind::GOOBER => d[11] != 0,
            kind::FLAGSTAND => d[5] != 0,
            kind::FLAGDROP => d[3] != 0,
            _ => true,
        }
    }

    /** @brief `IsDespawnAtAction`: consumable chests and goobers. */
    fn despawn_at_action(&self) -> bool {
        match self.kind {
            kind::CHEST => self.data[3] != 0,
            kind::GOOBER => self.data[5] != 0,
            _ => false,
        }
    }

    /** @brief `IsServerOnly`: helpers no client is told about. */
    fn server_only(&self) -> bool {
        let d = &self.data;
        match self.kind {
            kind::GENERIC => d[2] != 0,
            kind::TRAP => d[8] != 0,
            kind::SPELL_FOCUS => d[3] != 0,
            kind::AURA_GENERATOR => d[6] != 0,
            _ => false,
        }
    }

    /** @brief `IsLargeGameObject`. */
    fn large(&self) -> bool {
        let d = &self.data;
        match self.kind {
            kind::BUTTON => d[5] != 0,
            kind::QUESTGIVER => d[8] != 0,
            kind::GENERIC => d[3] != 0,
            kind::TRAP => d[10] != 0,
            kind::SPELL_FOCUS => d[5] != 0,
            kind::GOOBER => d[13] != 0,
            kind::SPELLCASTER => d[3] != 0,
            kind::CAPTURE_POINT => d[11] != 0,
            _ => false,
        }
    }

    /** @brief `IsInfiniteGameObject`: seen from anywhere in the loaded part of the map. */
    fn infinite(&self) -> bool {
        matches!(self.kind, kind::DOOR | kind::FLAGSTAND | kind::FLAGDROP)
    }
}

/** @brief One row of `gameobject`. */
#[derive(Clone, Debug, Default)]
pub struct GameObjectSpawn {
    pub guid: u32,
    pub id: u32,
    pub map: u32,
    pub pos: [f32; 4],
    pub rotation: [f32; 4],
    pub spawn_min: i32,
    pub anim_progress: u32,
    pub state: u32,
    pub spawn_flags: u32,
    pub visibility_mod: f32,
}

/** @brief Spawns and templates of game objects. */
pub struct GameObjectData {
    pub templates: HashMap<u32, GameObjectTemplate>,
    pub spawns: Vec<GameObjectSpawn>,
    guid_scale: HashMap<u64, f32>,
}

/** @brief Column `i` of a row, or the type's default for NULL or a failed conversion. */
fn col<T: tw_db::mysql::prelude::FromValue + Default>(row: &mut Row, i: usize) -> T {
    row.take_opt(i).and_then(Result::ok).unwrap_or_default()
}

impl GameObjectData {
    /** @brief Loads templates, enabled and disabled spawns, and per-GUID scales. */
    pub fn load(world: &Pool) -> Result<Self, String> {
        let e = |e: tw_db::mysql::Error| e.to_string();
        let mut c = world.get_conn().map_err(e)?;
        let templates = c
            .query::<Row, _>(
                "SELECT entry, type, displayId, name, faction, flags, size, data0, data1, data2, data3, \
                 data4, data5, data6, data7, data8, data9, data10, data11, data12, data13, data14, data15, \
                 data16, data17, data18, data19, data20, data21, data22, data23, phase_quest_id \
                 FROM gameobject_template",
            )
            .map_err(e)?
            .into_iter()
            .map(|mut r| {
                let mut data = [0u32; 24];
                for (i, d) in data.iter_mut().enumerate() {
                    // Some data columns hold negative numbers (quest ids, cooldowns): keep the bits.
                    *d = col::<i64>(&mut r, 7 + i) as u32;
                }
                let t = GameObjectTemplate {
                    entry: col(&mut r, 0),
                    kind: col(&mut r, 1),
                    display_id: col(&mut r, 2),
                    name: col(&mut r, 3),
                    faction: col(&mut r, 4),
                    flags: col(&mut r, 5),
                    size: col(&mut r, 6),
                    data,
                    phase_quest_id: col(&mut r, 31),
                };
                (t.entry, t)
            })
            .collect();
        let spawns = c
            .query::<Row, _>(
                "SELECT guid, id, map, position_x, position_y, position_z, orientation, rotation0, rotation1, \
                 rotation2, rotation3, spawntimesecsmin, animprogress, state, spawn_flags, visibility_mod \
                 FROM gameobject ORDER BY guid",
            )
            .map_err(e)?
            .into_iter()
            .map(|mut r| GameObjectSpawn {
                guid: col(&mut r, 0),
                id: col(&mut r, 1),
                map: col(&mut r, 2),
                pos: [col(&mut r, 3), col(&mut r, 4), col(&mut r, 5), col(&mut r, 6)],
                rotation: [col(&mut r, 7), col(&mut r, 8), col(&mut r, 9), col(&mut r, 10)],
                spawn_min: col(&mut r, 11),
                anim_progress: col(&mut r, 12),
                state: col(&mut r, 13),
                spawn_flags: col(&mut r, 14),
                visibility_mod: col(&mut r, 15),
            })
            .collect();
        let guid_scale = c
            .query_map(
                "SELECT fullGuid, scale FROM object_scaling",
                |(g, s): (u64, f32)| (g, s),
            )
            .map_err(e)?
            .into_iter()
            .collect();
        Ok(Self {
            templates,
            spawns,
            guid_scale,
        })
    }

    /** @brief The full GUID of a spawn. */
    pub fn full_guid(spawn: &GameObjectSpawn) -> u64 {
        HIGHGUID_GAMEOBJECT << 48 | u64::from(spawn.id) << 24 | u64::from(spawn.guid)
    }

    /** @brief Whether a spawn is ever loaded (`SPAWN_FLAG_DISABLED`). */
    pub fn enabled(spawn: &GameObjectSpawn) -> bool {
        spawn.spawn_flags & SPAWN_FLAG_DISABLED == 0
    }

    /** @brief The fields `LoadFromDB` leaves (dynamic flags are per viewer and come at send time). */
    pub fn build_fields(&self, spawn: &GameObjectSpawn) -> Option<Fields> {
        let t = self.templates.get(&spawn.id)?;
        let guid = Self::full_guid(spawn);
        let mut f = Fields::new(type_id::GAMEOBJECT);
        f.set(object::OBJECT_FIELD_GUID, guid as u32);
        f.set(object::OBJECT_FIELD_GUID + 1, (guid >> 32) as u32);
        f.set(object::OBJECT_FIELD_TYPE, GO_TYPE_MASK);
        f.set(object::OBJECT_FIELD_ENTRY, t.entry);
        f.set_f32(
            object::OBJECT_FIELD_SCALE_X,
            self.guid_scale.get(&guid).copied().unwrap_or(t.size),
        );
        for (i, v) in spawn.pos.iter().enumerate() {
            f.set_f32(go::GAMEOBJECT_POS_X + i as u16, *v);
        }
        f.set_f32(go::GAMEOBJECT_ROTATION, spawn.rotation[0]);
        f.set_f32(go::GAMEOBJECT_ROTATION + 1, spawn.rotation[1]);
        let (r2, r3) = rotation_tail(spawn.pos[3], spawn.rotation[2], spawn.rotation[3]);
        f.set_f32(go::GAMEOBJECT_ROTATION + 2, r2);
        f.set_f32(go::GAMEOBJECT_ROTATION + 3, r3);
        f.set(go::GAMEOBJECT_FACTION, t.faction);
        let mut flags = t.flags;
        if t.kind == kind::TRANSPORT {
            flags |= GO_FLAG_TRANSPORT | GO_FLAG_NODESPAWN;
        }
        if !t.despawn_possible() && !t.despawn_at_action() && spawn.spawn_min >= 0 {
            flags |= GO_FLAG_NODESPAWN;
        }
        f.set(go::GAMEOBJECT_FLAGS, flags);
        f.set(go::GAMEOBJECT_DISPLAYID, t.display_id);
        f.set(go::GAMEOBJECT_STATE, spawn.state);
        f.set(go::GAMEOBJECT_TYPE_ID, t.kind);
        f.set(go::GAMEOBJECT_ANIMPROGRESS, spawn.anim_progress);
        Some(f)
    }

    /**
     * @brief Whether a living, non-GM player sees the spawn at all: spawned (`isSpawned` with its respawn
     * time), not server-only, phase quest turned in. Stealthed traps and the invisible mana cell are left
     * out until stealth detection exists.
     */
    pub fn visible_to_player(
        &self,
        spawn: &GameObjectSpawn,
        respawn_at: Option<i64>,
        now: i64,
        rewarded: &BTreeSet<u32>,
    ) -> bool {
        let Some(t) = self.templates.get(&spawn.id) else {
            return false;
        };
        if t.kind == kind::TRANSPORT {
            return true;
        }
        let always = !t.despawn_possible() && !t.despawn_at_action() && spawn.spawn_min >= 0;
        let spawned = always || (spawn.spawn_min >= 0 && !respawn_at.is_some_and(|r| r > now));
        spawned
            && !t.server_only()
            && (t.phase_quest_id == 0 || rewarded.contains(&t.phase_quest_id))
    }

    /** @brief The distance a spawn may be seen from beyond the normal range (`GetVisibilityModifier`). */
    pub fn visibility_modifier(&self, spawn: &GameObjectSpawn) -> f32 {
        let Some(t) = self.templates.get(&spawn.id) else {
            return 0.0;
        };
        // The spawn's own modifier is set after the template's and wins.
        if spawn.visibility_mod != 0.0 {
            spawn.visibility_mod
        } else if t.infinite() {
            MAX_VISIBILITY_DISTANCE
        } else if t.large() {
            VISIBILITY_DISTANCE_LARGE
        } else {
            0.0
        }
    }

    /** @brief A standing game object's create block: HAS_POSITION | ALL with the spawn point. */
    pub fn create_block(spawn: &GameObjectSpawn, fields: &Fields) -> Vec<u8> {
        use tw_kernel::fields::{NoRewrite, Viewer};
        use tw_proto::update::{flag, kind as block};
        use tw_proto::update_block::{Block, MovementBlock};
        let b = Block::Create {
            kind: block::CREATE_OBJECT,
            guid: Self::full_guid(spawn),
            type_id: type_id::GAMEOBJECT,
            movement: MovementBlock {
                flags: flag::HAS_POSITION | flag::ALL,
                living: None,
                position: Some(spawn.pos),
                high_guid: 0,
                all: 1,
                victim: 0,
                transport_time: 0,
            },
            values: fields.create_values(
                Viewer {
                    is_self: false,
                    game_master: false,
                },
                false,
                &NoRewrite,
            ),
        };
        let mut w = tw_proto::Writer::new();
        b.write(&mut w);
        w.into_bytes()
    }
}

impl GameObjectData {
    /** @brief SMSG_GAMEOBJECT_QUERY_RESPONSE (`HandleGameObjectQueryOpcode`, no locales). */
    pub fn query_response(&self, entry: u32) -> tw_proto::Packet {
        use tw_proto::opcodes::SMSG_GAMEOBJECT_QUERY_RESPONSE;
        let mut w = tw_proto::Writer::new();
        let Some(t) = self.templates.get(&entry) else {
            w.u32(entry | 0x8000_0000);
            return tw_proto::Packet::new(SMSG_GAMEOBJECT_QUERY_RESPONSE, w.into_bytes());
        };
        w.u32(entry)
            .u32(t.kind)
            .u32(t.display_id)
            .cstring(&t.name)
            .u8(0)
            .u8(0)
            .u8(0)
            .u8(0);
        for d in t.data {
            w.u32(d);
        }
        tw_proto::Packet::new(SMSG_GAMEOBJECT_QUERY_RESPONSE, w.into_bytes())
    }
}

/**
 * @brief Rotation words 2 and 3 (`UpdateRotationFields`): the stored quaternion part, or, when both are 0,
 * sin and cos of half the orientation, computed in double as C++ does.
 */
fn rotation_tail(orientation: f32, r2: f32, r3: f32) -> (f32, f32) {
    if r2 == 0.0 && r3 == 0.0 {
        let half = f64::from(orientation / 2.0);
        (half.sin() as f32, half.cos() as f32)
    } else {
        (r2, r3)
    }
}
