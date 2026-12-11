/*!
 * @brief Creatures standing in the world: spawns, templates and the update fields `Creature::LoadFromDB`
 * gives them (`Create`, `InitEntry`, `UpdateEntry`, `SelectLevel`, `LoadCreatureAddon`, `UpdateAllStats`
 * without auras). The random draws (which id of a multi-id spawn, level, model, model gender) come in as
 * a `Choice`, so a check can take them from the oracle and the live server from its own generator.
 * All creature rate settings are 1 on this server, so they are left out.
 */

use std::collections::HashMap;
use std::path::Path;

use tw_data::dbc::DbcFile;
use tw_db::mysql::prelude::Queryable;
use tw_db::mysql::{Pool, Row};
use tw_kernel::fields::{Fields, type_id};
use tw_proto::update_fields::{object, unit};

/** @brief `HIGHGUID_UNIT`. */
pub const HIGHGUID_UNIT: u64 = 0xF130;
/** @brief `TYPEMASK_OBJECT | TYPEMASK_UNIT`. */
const UNIT_TYPE_MASK: u32 = 0x09;
/** @brief `SPAWN_FLAG_DISABLED`: never loaded. */
pub const SPAWN_FLAG_DISABLED: u32 = 0x02;
/** @brief `SPAWN_FLAG_DEAD`: spawns as a corpse. */
pub const SPAWN_FLAG_DEAD: u32 = 0x80;
/** @brief `INHABIT_WATER`. */
const INHABIT_WATER: u32 = 2;
/** @brief `CREATURE_TYPE_GIANT`: walks under water instead of swimming. */
const CREATURE_TYPE_GIANT: u32 = 5;
/** @brief `UNIT_FLAG_PVP`. */
const UNIT_FLAG_PVP: u32 = 0x1000;
/** @brief `UNIT_FLAG_USE_SWIM_ANIMATION`. */
const UNIT_FLAG_USE_SWIM_ANIMATION: u32 = 0x8000;
/** @brief `UNIT_DYNFLAG_DEAD`. */
const UNIT_DYNFLAG_DEAD: u32 = 0x20;
/** @brief `CREATURE_FLAG_EXTRA_PVP`. */
const CREATURE_FLAG_EXTRA_PVP: u32 = 0x0008_0000;
/** @brief `CREATURE_FLAG_EXTRA_INVISIBLE`: triggers and other helpers no player sees. */
const CREATURE_FLAG_EXTRA_INVISIBLE: u32 = 0x80;
/** @brief `UNIT_NPC_FLAG_SPIRITHEALER | UNIT_NPC_FLAG_SPIRITGUIDE`: seen by the dead only. */
const UNIT_NPC_FLAG_SPIRIT_SERVICE: u32 = 0x20 | 0x40;
/** @brief `SPAWN_FLAG_NOT_VISIBLE`. */
const SPAWN_FLAG_NOT_VISIBLE: u32 = 0x40;
/** @brief `CREATURE_FLAG_EXTRA_APPEAR_DEAD`. */
const CREATURE_FLAG_EXTRA_APPEAR_DEAD: u32 = 0x0800_0000;
/** @brief `UNIT_BYTE2_FLAG_AURAS`, set on every creature. */
const UNIT_BYTE2_FLAG_AURAS: u32 = 0x10;
/** @brief `SHEATH_STATE_MELEE`. */
const SHEATH_STATE_MELEE: u8 = 1;
/** @brief `ITEM_CLASS_WEAPON`: an off-hand weapon gives off-hand damage. */
const ITEM_CLASS_WEAPON: u8 = 2;
/** @brief Power types (`Powers`). */
const POWER_MANA: u32 = 0;
const POWER_RAGE: u32 = 1;
const POWER_ENERGY: u32 = 3;
/** @brief `CLASS_ROGUE`: creatures of this class without mana use energy. */
const CLASS_ROGUE: u8 = 4;
/** @brief Fallbacks of `UpdateModelData` without model data. */
const DEFAULT_MODEL_SIZE: f32 = 1.5;
/** @brief `MOVEFLAG_WALK_MODE`: creatures walk unless their template says always run. */
const MOVEFLAG_WALK_MODE: u32 = 0x100;
/** @brief `CREATURE_FLAG_EXTRA_ALWAYS_RUN`. */
const CREATURE_FLAG_EXTRA_ALWAYS_RUN: u32 = 0x0200_0000;
/** @brief `baseMoveSpeed`: walk, run, run back, swim, swim back, turn rate. */
pub const BASE_MOVE_SPEED: [f32; 6] = [2.5, 7.0, 4.5, 4.722_222, 2.5, 3.141_594];
/** @brief `BASE_ATTACK_TIME`, used for templates that leave attack times at 0. */
const BASE_ATTACK_TIME: u32 = 2000;

/** @brief The `creature_template` columns that shape a creature's fields. */
#[derive(Clone, Debug, Default)]
pub struct CreatureTemplate {
    pub entry: u32,
    pub display_ids: [u32; 4],
    pub mount_display_id: u32,
    pub name: String,
    pub level_min: u32,
    pub level_max: u32,
    pub health_min: u32,
    pub health_max: u32,
    pub mana_min: u32,
    pub mana_max: u32,
    pub armor: i32,
    pub faction: u32,
    pub npc_flags: u32,
    pub speed_walk: f32,
    pub speed_run: f32,
    pub scale: f32,
    pub rank: u32,
    pub dmg_min: f32,
    pub dmg_max: f32,
    pub attack_power: u32,
    pub dmg_multiplier: f32,
    pub base_attack_time: u32,
    pub ranged_attack_time: u32,
    pub unit_class: u8,
    pub unit_flags: u32,
    pub dynamic_flags: u32,
    pub ranged_dmg_min: f32,
    pub ranged_dmg_max: f32,
    pub ranged_attack_power: u32,
    pub creature_type: u32,
    /** @brief Holy, fire, nature, frost, shadow, arcane. */
    pub resistances: [i32; 6],
    pub inhabit_type: u32,
    pub equipment_id: u32,
    pub flags_extra: u32,
    /** @brief Quest a player must have turned in to see the creature (0: none). */
    pub phase_quest_id: u32,
    pub subname: String,
    pub type_flags: u32,
    pub beast_family: u32,
    pub pet_spell_list_id: u32,
    pub civilian: u8,
    pub racial_leader: u8,
    /** @brief `creature_loot_template` entry (0: no item loot). */
    pub loot_id: u32,
    pub gold_min: u32,
    pub gold_max: u32,
    pub gossip_menu_id: u32,
    /** @brief Aggro radius at equal level (`detection_range`). */
    pub detection_range: f32,
    /** @brief Melee damage school (`dmg_school`, a school index). */
    pub dmg_school: u32,
    /** @brief Schools the creature takes no damage from. */
    pub school_immune_mask: u32,
    /** @brief Mechanics the creature is permanently immune to (bit = mechanic - 1). */
    pub mechanic_immune_mask: u32,
    /** @brief `call_for_help_range` (`m_callForHelpDist`). */
    pub call_for_help_range: f32,
    /** @brief `spell_list_id`: the creature_spells list its AI casts from. */
    pub spell_list_id: u32,
    /** @brief `regeneration`: REGEN_FLAG_HEALTH 1, REGEN_FLAG_POWER 2. */
    pub regeneration: u32,
}

/** @brief One spell of a `creature_spells` list (`CreatureSpellsEntry`). */
#[derive(Clone, Debug, Default)]
pub struct CreatureSpell {
    pub spell_id: u32,
    pub probability: u32,
    pub cast_target: u32,
    pub target_param1: u32,
    pub target_param2: u32,
    pub cast_flags: u32,
    pub delay_initial: (u32, u32),
    pub delay_repeat: (u32, u32),
    pub script_id: u32,
}

/** @brief One row of `creature`. */
#[derive(Clone, Debug, Default)]
pub struct CreatureSpawn {
    pub guid: u32,
    pub ids: [u32; 4],
    pub map: u32,
    pub pos: [f32; 4],
    pub health_percent: f32,
    pub mana_percent: f32,
    pub spawn_flags: u32,
    /** @brief spawntimesecsmin, spawntimesecsmax. */
    pub respawn_secs: (u32, u32),
}

/** @brief One row of `creature_addon`; negative ids mean "use the template". */
#[derive(Clone, Debug, Default)]
pub struct CreatureAddon {
    pub display_id: u32,
    pub mount_display_id: i32,
    pub equipment_id: i32,
    pub stand_state: u8,
    pub sheath_state: u8,
    pub emote_state: u32,
}

/** @brief What a virtual item shows: display id, class, subclass, material, inventory type, sheath. */
#[derive(Clone, Copy, Debug, Default)]
struct ItemVisual {
    display: u32,
    class: u8,
    subclass: u8,
    material: u8,
    inventory_type: u8,
    sheath: u32,
}

/** @brief A model as `UpdateModelData` and `GetCreatureDisplayInfoRandomGender` see it. */
#[derive(Clone, Copy, Debug, Default)]
struct DisplayModel {
    /** @brief CreatureDisplayInfo scale. */
    scale: f32,
    /** @brief CreatureModelData scale, if the model exists. */
    model_scale: Option<f32>,
    /** @brief creature_display_info_addon: bounding radius, combat reach, gender, other-gender display. */
    addon: Option<(f32, f32, u8, u32)>,
}

/** @brief The random draws of a spawn. */
#[derive(Clone, Copy, Debug)]
pub struct Choice {
    /** @brief The creature id taken from the spawn's id list. */
    pub entry: u32,
    pub level: u32,
    /** @brief The model after the gender draw. */
    pub display: u32,
}

/** @brief Spawns and everything needed to build their fields. */
pub struct CreatureData {
    pub templates: HashMap<u32, CreatureTemplate>,
    pub spawns: Vec<CreatureSpawn>,
    addons: HashMap<u32, CreatureAddon>,
    /** @brief `auras` columns: per template entry and per spawn guid (addon), spell ids in order. */
    template_auras: HashMap<u32, Vec<u32>>,
    /** @brief creature_template xp_multiplier per entry. */
    pub xp_multiplier: HashMap<u32, f32>,
    addon_auras: HashMap<u32, Vec<u32>>,
    equipment: HashMap<u32, [u32; 3]>,
    items: HashMap<u32, ItemVisual>,
    displays: HashMap<u32, DisplayModel>,
    guid_scale: HashMap<u64, f32>,
    /** @brief `creature_spells` by list id: the spells in column order (empty slots dropped). */
    pub spell_lists: HashMap<u32, Vec<CreatureSpell>>,
}

/** @brief Column `i` of a row, or the type's default for NULL or a failed conversion. */
fn col<T: tw_db::mysql::prelude::FromValue + Default>(row: &mut Row, i: usize) -> T {
    row.take_opt(i).and_then(Result::ok).unwrap_or_default()
}

impl CreatureData {
    /** @brief Loads templates, spawns, addons, equipment, item visuals, models and per-guid scales. */
    pub fn load(dbc_dir: &Path, world: &Pool) -> Result<Self, String> {
        let e = |e: tw_db::mysql::Error| e.to_string();
        let mut c = world.get_conn().map_err(e)?;
        let rows: Vec<Row> = c
            .query(
                "SELECT entry, display_id1, display_id2, display_id3, display_id4, mount_display_id, name, \
                 level_min, level_max, health_min, health_max, mana_min, mana_max, armor, faction, npc_flags, \
                 speed_walk, speed_run, scale, `rank`, dmg_min, dmg_max, attack_power, dmg_multiplier, \
                 base_attack_time, ranged_attack_time, unit_class, unit_flags, dynamic_flags, ranged_dmg_min, \
                 ranged_dmg_max, ranged_attack_power, type, holy_res, fire_res, nature_res, frost_res, \
                 shadow_res, arcane_res, inhabit_type, equipment_id, flags_extra, phase_quest_id, subname, type_flags, beast_family, \
                 pet_spell_list_id, civilian, racial_leader, loot_id, gold_min, gold_max, gossip_menu_id, detection_range, dmg_school, school_immune_mask, mechanic_immune_mask, call_for_help_range, spell_list_id, regeneration FROM creature_template",
            )
            .map_err(e)?;
        let mut templates: HashMap<u32, CreatureTemplate> = rows
            .into_iter()
            .map(|mut r| {
                let t = CreatureTemplate {
                    entry: col(&mut r, 0),
                    display_ids: [
                        col(&mut r, 1),
                        col(&mut r, 2),
                        col(&mut r, 3),
                        col(&mut r, 4),
                    ],
                    mount_display_id: col(&mut r, 5),
                    name: col(&mut r, 6),
                    level_min: col(&mut r, 7),
                    level_max: col(&mut r, 8),
                    health_min: col(&mut r, 9),
                    health_max: col(&mut r, 10),
                    mana_min: col(&mut r, 11),
                    mana_max: col(&mut r, 12),
                    armor: col(&mut r, 13),
                    faction: col(&mut r, 14),
                    npc_flags: col(&mut r, 15),
                    speed_walk: col(&mut r, 16),
                    speed_run: col(&mut r, 17),
                    scale: col(&mut r, 18),
                    rank: col(&mut r, 19),
                    dmg_min: col(&mut r, 20),
                    dmg_max: col(&mut r, 21),
                    attack_power: col(&mut r, 22),
                    dmg_multiplier: col(&mut r, 23),
                    base_attack_time: col(&mut r, 24),
                    ranged_attack_time: col(&mut r, 25),
                    unit_class: col(&mut r, 26),
                    unit_flags: col(&mut r, 27),
                    dynamic_flags: col(&mut r, 28),
                    ranged_dmg_min: col(&mut r, 29),
                    ranged_dmg_max: col(&mut r, 30),
                    ranged_attack_power: col(&mut r, 31),
                    creature_type: col(&mut r, 32),
                    resistances: [
                        col(&mut r, 33),
                        col(&mut r, 34),
                        col(&mut r, 35),
                        col(&mut r, 36),
                        col(&mut r, 37),
                        col(&mut r, 38),
                    ],
                    inhabit_type: col(&mut r, 39),
                    equipment_id: col(&mut r, 40),
                    flags_extra: col(&mut r, 41),
                    phase_quest_id: col(&mut r, 42),
                    subname: col(&mut r, 43),
                    type_flags: col(&mut r, 44),
                    beast_family: col(&mut r, 45),
                    pet_spell_list_id: col(&mut r, 46),
                    civilian: col(&mut r, 47),
                    racial_leader: col(&mut r, 48),
                    loot_id: col(&mut r, 49),
                    gold_min: col(&mut r, 50),
                    gold_max: col(&mut r, 51),
                    gossip_menu_id: col(&mut r, 52),
                    detection_range: col(&mut r, 53),
                    dmg_school: col(&mut r, 54),
                    school_immune_mask: col(&mut r, 55),
                    mechanic_immune_mask: col(&mut r, 56),
                    call_for_help_range: col(&mut r, 57),
                    spell_list_id: col(&mut r, 58),
                    regeneration: col(&mut r, 59),
                };
                (t.entry, t)
            })
            .collect();
        let spawns = c
            .query::<Row, _>(
                "SELECT guid, id, id2, id3, id4, map, position_x, position_y, position_z, orientation, \
                 health_percent, mana_percent, spawn_flags, spawntimesecsmin, spawntimesecsmax FROM creature \
                 ORDER BY guid",
            )
            .map_err(e)?
            .into_iter()
            .map(|mut r| CreatureSpawn {
                guid: col(&mut r, 0),
                ids: [col(&mut r, 1), col(&mut r, 2), col(&mut r, 3), col(&mut r, 4)],
                map: col(&mut r, 5),
                pos: [col(&mut r, 6), col(&mut r, 7), col(&mut r, 8), col(&mut r, 9)],
                health_percent: col(&mut r, 10),
                mana_percent: col(&mut r, 11),
                spawn_flags: col(&mut r, 12),
                respawn_secs: (col(&mut r, 13), col(&mut r, 14)),
            })
            .collect();
        let parse_ids = |t: Option<String>| -> Vec<u32> {
            t.unwrap_or_default().split(' ').filter_map(|x| x.trim().parse().ok()).filter(|&x| x != 0).collect()
        };
        let xp_multiplier: HashMap<u32, f32> = c
            .query::<(u32, f32), _>("SELECT entry, xp_multiplier FROM creature_template")
            .map_err(e)?
            .into_iter()
            .collect();
        let template_auras: HashMap<u32, Vec<u32>> = c
            .query::<(u32, Option<String>), _>("SELECT entry, auras FROM creature_template")
            .map_err(e)?
            .into_iter()
            .map(|(k, a)| (k, parse_ids(a)))
            .filter(|(_, v)| !v.is_empty())
            .collect();
        let addon_auras: HashMap<u32, Vec<u32>> = c
            .query::<(u32, Option<String>), _>("SELECT guid, auras FROM creature_addon")
            .map_err(e)?
            .into_iter()
            .map(|(k, a)| (k, parse_ids(a)))
            .filter(|(_, v)| !v.is_empty())
            .collect();
        let addons = c
            .query::<Row, _>(
                "SELECT guid, display_id, mount_display_id, equipment_id, stand_state, sheath_state, \
                 emote_state FROM creature_addon",
            )
            .map_err(e)?
            .into_iter()
            .map(|mut r| {
                (
                    col(&mut r, 0),
                    CreatureAddon {
                        display_id: col(&mut r, 1),
                        mount_display_id: col(&mut r, 2),
                        equipment_id: col(&mut r, 3),
                        stand_state: col(&mut r, 4),
                        sheath_state: col(&mut r, 5),
                        emote_state: col(&mut r, 6),
                    },
                )
            })
            .collect();
        let equipment = c
            .query_map(
                "SELECT entry, equipentry1, equipentry2, equipentry3 FROM creature_equip_template",
                |(entry, a, b, d): (u32, u32, u32, u32)| (entry, [a, b, d]),
            )
            .map_err(e)?
            .into_iter()
            .collect();
        let items = c
            .query::<Row, _>(
                "SELECT entry, display_id, class, subclass, material, inventory_type, sheath FROM item_template",
            )
            .map_err(e)?
            .into_iter()
            .map(|mut r| {
                (
                    col(&mut r, 0),
                    ItemVisual {
                        display: col(&mut r, 1),
                        class: col(&mut r, 2),
                        subclass: col(&mut r, 3),
                        material: col::<i32>(&mut r, 4) as u8,
                        inventory_type: col(&mut r, 5),
                        sheath: col(&mut r, 6),
                    },
                )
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
        let display_addon: HashMap<u32, (f32, f32, u8, u32)> = c
            .query_map(
                "SELECT display_id, bounding_radius, combat_reach, gender, display_id_other_gender \
                 FROM creature_display_info_addon",
                |(id, b, r, g, o): (u32, f32, f32, u8, u32)| (id, (b, r, g, o)),
            )
            .map_err(e)?
            .into_iter()
            .collect();

        let open = |name: &str| {
            let format = tw_data::dbc_formats::DBC_FILES
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, f)| *f)
                .ok_or_else(|| format!("no format for {name}"))?;
            DbcFile::open(dbc_dir.join(name), format).map_err(|e| format!("{name}: {e}"))
        };
        let models = open("CreatureModelData.dbc")?;
        let model_scale: HashMap<u32, f32> = (0..models.len())
            .map(|r| (models.u32(r, 0), models.f32(r, 4)))
            .collect();
        let dbc = open("CreatureDisplayInfo.dbc")?;
        let displays: HashMap<u32, DisplayModel> = (0..dbc.len())
            .map(|r| {
                let id = dbc.u32(r, 0);
                (
                    id,
                    DisplayModel {
                        scale: dbc.f32(r, 4),
                        model_scale: model_scale.get(&dbc.u32(r, 1)).copied(),
                        addon: display_addon.get(&id).copied(),
                    },
                )
            })
            .collect();

        // ObjectMgr::CheckCreatureTemplate fix-ups that reach the fields.
        for t in templates.values_mut() {
            for id in &mut t.display_ids {
                if *id != 0 && !displays.contains_key(id) {
                    *id = 0;
                }
            }
            if t.mount_display_id != 0 && !displays.contains_key(&t.mount_display_id) {
                t.mount_display_id = 0;
            }
            if t.scale <= 0.0 {
                t.scale = t
                    .display_ids
                    .iter()
                    .find_map(|id| displays.get(id))
                    .map_or(1.0, |d| d.scale);
            }
            if t.base_attack_time == 0 {
                t.base_attack_time = BASE_ATTACK_TIME;
            }
            if t.ranged_attack_time == 0 {
                t.ranged_attack_time = BASE_ATTACK_TIME;
            }
            if t.inhabit_type == 0 || t.inhabit_type > 7 {
                t.inhabit_type = 7;
            }
        }
        let mut spell_lists: HashMap<u32, Vec<CreatureSpell>> = HashMap::new();
        let cols: String = (1..=8)
            .map(|k| {
                format!(
                    "spellId_{k}, probability_{k}, castTarget_{k}, targetParam1_{k}, targetParam2_{k}, castFlags_{k}, \
                     delayInitialMin_{k}, delayInitialMax_{k}, delayRepeatMin_{k}, delayRepeatMax_{k}, scriptId_{k}"
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        for mut r in c.query::<Row, _>(format!("SELECT entry, {cols} FROM creature_spells")).map_err(e)? {
            let entry: u32 = col(&mut r, 0);
            let list = spell_lists.entry(entry).or_default();
            for k in 0..8 {
                let b = 1 + k * 11;
                let spell_id: u32 = col(&mut r, b);
                if spell_id == 0 {
                    continue;
                }
                // LoadCreatureSpells: probability 0 or above 100 means 100; timers are stored in seconds;
                // a spell with min above max is skipped.
                let probability: u32 = col(&mut r, b + 1);
                let ms = |r: &mut Row, i: usize| col::<u32>(r, i) * 1000;
                let delay_initial = (ms(&mut r, b + 6), ms(&mut r, b + 7));
                let delay_repeat = (ms(&mut r, b + 8), ms(&mut r, b + 9));
                if delay_initial.0 > delay_initial.1 || delay_repeat.0 > delay_repeat.1 {
                    continue;
                }
                list.push(CreatureSpell {
                    spell_id,
                    probability: if probability == 0 || probability > 100 { 100 } else { probability },
                    cast_target: col(&mut r, b + 2),
                    target_param1: col(&mut r, b + 3),
                    target_param2: col(&mut r, b + 4),
                    cast_flags: col(&mut r, b + 5),
                    delay_initial,
                    delay_repeat,
                    script_id: col(&mut r, b + 10),
                });
            }
        }
        Ok(Self {
            spell_lists,
            templates,
            spawns,
            addons,
            template_auras,
            addon_auras,
            xp_multiplier,
            equipment,
            items,
            displays,
            guid_scale,
        })
    }

    /** @brief The full GUID of a spawn: the first id of its list, whatever id was chosen. */
    pub fn full_guid(spawn: &CreatureSpawn) -> u64 {
        Self::unit_guid(spawn.ids[0], spawn.guid)
    }

    /** @brief `ObjectGuid(HIGHGUID_UNIT, entry, low)`: the entry is the id chosen for the spawn. */
    pub fn unit_guid(entry: u32, low: u32) -> u64 {
        HIGHGUID_UNIT << 48 | u64::from(entry) << 24 | u64::from(low)
    }

    /** @brief `LoadCreatureAddon` aura list: the addon's auras, else the template's. */
    pub fn default_auras(&self, guid: u32, entry: u32) -> &[u32] {
        if let Some(a) = self.addon_auras.get(&guid) {
            return a;
        }
        self.template_auras.get(&entry).map_or(&[], Vec::as_slice)
    }

    /** @brief A template by entry. */
    pub fn template(&self, entry: u32) -> Option<&CreatureTemplate> {
        self.templates.get(&entry)
    }

    /** @brief The addon row of a spawn. */
    pub fn addon(&self, guid: u32) -> Option<&CreatureAddon> {
        self.addons.get(&guid)
    }

    /**
     * @brief Display ids a choice can come from: the addon's model or the template's list, then for
     * each its other-gender model (`ChooseDisplayId`, `GetCreatureDisplayInfoRandomGender`).
     */
    pub fn display_options(&self, spawn: &CreatureSpawn, t: &CreatureTemplate) -> Vec<u32> {
        let base: Vec<u32> = match self.addon(spawn.guid) {
            Some(a) if a.display_id != 0 => vec![a.display_id],
            _ => t.display_ids.iter().copied().filter(|&d| d != 0).collect(),
        };
        let mut out = Vec::new();
        for d in base {
            out.push(d);
            if let Some((_, _, _, other)) = self.displays.get(&d).and_then(|m| m.addon)
                && other != 0
                && self.displays.get(&other).is_some_and(|m| m.addon.is_some())
            {
                out.push(other);
            }
        }
        out
    }

    /**
     * @brief The fields of a spawn as `Creature::LoadFromDB` leaves them, without auras.
     * `dead`: spawned dead or waiting for its respawn time.
     */
    pub fn build_fields(
        &self,
        spawn: &CreatureSpawn,
        choice: Choice,
        dead: bool,
    ) -> Option<Fields> {
        use unit::*;
        let t = self.templates.get(&choice.entry)?;
        let addon = self.addon(spawn.guid);
        let guid = Self::unit_guid(choice.entry, spawn.guid);
        let mut f = Fields::new(type_id::UNIT);
        f.set(object::OBJECT_FIELD_GUID, guid as u32);
        f.set(object::OBJECT_FIELD_GUID + 1, (guid >> 32) as u32);
        f.set(object::OBJECT_FIELD_TYPE, UNIT_TYPE_MASK);
        f.set(object::OBJECT_FIELD_ENTRY, t.entry);
        let scale = self.guid_scale.get(&guid).copied().unwrap_or(t.scale);
        f.set_f32(object::OBJECT_FIELD_SCALE_X, scale);

        // InitEntry: class, power type, model.
        let power_type = if t.mana_min > 0 {
            POWER_MANA
        } else if t.unit_class == CLASS_ROGUE {
            POWER_ENERGY
        } else {
            POWER_RAGE
        };
        let model = self.displays.get(&choice.display);
        let gender = model.and_then(|m| m.addon).map_or(0, |a| a.2);
        f.set(
            UNIT_FIELD_BYTES_0,
            u32::from(t.unit_class) << 8 | u32::from(gender) << 16 | power_type << 24,
        );
        f.set(UNIT_FIELD_DISPLAYID, choice.display);
        f.set(UNIT_FIELD_NATIVEDISPLAYID, choice.display);
        let (bounding, reach) = match model {
            Some(m) if m.scale != 0.0 && m.addon.is_some_and(|a| a.0 != 0.0) => {
                let a = m.addon.expect("addon");
                let native = m.model_scale.map_or(m.scale, |s| s * m.scale);
                let native = if native <= 0.0 { 1.0 } else { native };
                ((scale / native) * a.0, (scale / native) * a.1)
            }
            _ => (DEFAULT_MODEL_SIZE, DEFAULT_MODEL_SIZE),
        };
        f.set_f32(UNIT_FIELD_BOUNDINGRADIUS, bounding);
        f.set_f32(UNIT_FIELD_COMBATREACH, reach);
        let equipment = match addon {
            Some(a) if a.equipment_id >= 0 => a.equipment_id as u32,
            _ => t.equipment_id,
        };
        let mut offhand_weapon = false;
        if let Some(slots) = self.equipment.get(&equipment) {
            for (slot, item) in slots.iter().enumerate() {
                let Some(v) = self.items.get(item) else {
                    continue;
                };
                let slot = slot as u16;
                f.set(UNIT_VIRTUAL_ITEM_DISPLAY + slot, v.display);
                f.set(
                    UNIT_VIRTUAL_ITEM_INFO + slot * 2,
                    u32::from(v.class)
                        | u32::from(v.subclass) << 8
                        | u32::from(v.material) << 16
                        | u32::from(v.inventory_type) << 24,
                );
                f.set(UNIT_VIRTUAL_ITEM_INFO + slot * 2 + 1, v.sheath);
                if slot == 1 {
                    offhand_weapon = v.class == ITEM_CLASS_WEAPON;
                }
            }
        }
        f.set_f32(UNIT_MOD_CAST_SPEED, 1.0);

        // SelectLevel.
        let level = choice.level;
        f.set(UNIT_FIELD_LEVEL, level);
        let (lmin, lmax) = (t.level_min.min(t.level_max), t.level_min.max(t.level_max));
        let rel = if lmin == lmax {
            0.0
        } else {
            (level - lmin) as f32 / (lmax - lmin) as f32
        };
        let (hmin, hmax) = (
            t.health_min.min(t.health_max),
            t.health_min.max(t.health_max),
        );
        let mut health = hmin + (rel * (hmax - hmin) as f32) as u32;
        if health == 0 && hmax != 0 {
            health = 1;
        }
        let max_health = health.max(1);
        f.set(UNIT_FIELD_BASE_HEALTH, health);
        f.set(UNIT_FIELD_MAXHEALTH, max_health);
        let (mmin, mmax) = (t.mana_min.min(t.mana_max), t.mana_min.max(t.mana_max));
        let mana = mmin + (rel * (mmax - mmin) as f32) as u32;
        f.set(UNIT_FIELD_BASE_MANA, mana);
        f.set(UNIT_FIELD_MAXPOWER1, mana);

        // UpdateEntry.
        f.set(UNIT_FIELD_FACTIONTEMPLATE, t.faction);
        f.set(UNIT_NPC_FLAGS, t.npc_flags);
        f.set_f32(UNIT_FIELD_BASEATTACKTIME, t.base_attack_time as f32);
        f.set_f32(UNIT_FIELD_OFFHANDATTACKTIME, t.base_attack_time as f32);
        f.set_f32(UNIT_FIELD_RANGEDATTACKTIME, t.ranged_attack_time as f32);
        let mut unit_flags = t.unit_flags;
        if t.inhabit_type & INHABIT_WATER != 0 && t.creature_type != CREATURE_TYPE_GIANT {
            unit_flags |= UNIT_FLAG_USE_SWIM_ANIMATION;
        }
        // SetPvP: the extra flag decides, whatever the template's unit flags say.
        if t.flags_extra & CREATURE_FLAG_EXTRA_PVP != 0 {
            unit_flags |= UNIT_FLAG_PVP;
        } else {
            unit_flags &= !UNIT_FLAG_PVP;
        }
        f.set(UNIT_FIELD_FLAGS, unit_flags);
        // Appear-dead replaces the template's dynamic flags instead of adding to them.
        f.set(
            UNIT_DYNAMIC_FLAGS,
            if t.flags_extra & CREATURE_FLAG_EXTRA_APPEAR_DEAD != 0 {
                UNIT_DYNFLAG_DEAD
            } else {
                t.dynamic_flags
            },
        );
        f.set(UNIT_FIELD_RESISTANCES, t.armor as u32);
        // Holy resistance is always 0 for creatures (UpdateResistances).
        for (i, r) in t.resistances.iter().enumerate().skip(1) {
            f.set(UNIT_FIELD_RESISTANCES + 1 + i as u16, *r as u32);
        }
        f.set(UNIT_FIELD_ATTACK_POWER, t.attack_power);
        f.set(UNIT_FIELD_RANGED_ATTACK_POWER, t.ranged_attack_power);
        // AP factor (0.7 + 0.3 * AP now / AP in the database) is exactly 1 without auras.
        let main = [t.dmg_min * t.dmg_multiplier, t.dmg_max * t.dmg_multiplier];
        f.set_f32(UNIT_FIELD_MINDAMAGE, main[0]);
        f.set_f32(UNIT_FIELD_MAXDAMAGE, main[1]);
        // Off-hand damage carries the unit's default 50 % TOTAL_PCT modifier (Unit constructor).
        if offhand_weapon {
            f.set_f32(UNIT_FIELD_MINOFFHANDDAMAGE, main[0] * 0.5);
            f.set_f32(UNIT_FIELD_MAXOFFHANDDAMAGE, main[1] * 0.5);
        }
        f.set_f32(
            UNIT_FIELD_MINRANGEDDAMAGE,
            t.ranged_dmg_min * t.dmg_multiplier,
        );
        f.set_f32(
            UNIT_FIELD_MAXRANGEDDAMAGE,
            t.ranged_dmg_max * t.dmg_multiplier,
        );

        // LoadCreatureAddon.
        let (mount, stand, sheath, emote) = match addon {
            Some(a) => (
                u32::try_from(a.mount_display_id).unwrap_or(0),
                a.stand_state,
                a.sheath_state,
                a.emote_state,
            ),
            None => (t.mount_display_id, 0, SHEATH_STATE_MELEE, 0),
        };
        if mount != 0 && self.displays.contains_key(&mount) {
            f.set(UNIT_FIELD_MOUNTDISPLAYID, mount);
        }
        f.set(UNIT_FIELD_BYTES_1, u32::from(stand));
        f.set(
            UNIT_FIELD_BYTES_2,
            u32::from(sheath) | UNIT_BYTE2_FLAG_AURAS << 8,
        );
        f.set(UNIT_NPC_EMOTESTATE, emote);

        // LoadFromDB: current health and mana from the spawn's percentages, capped by the maxima.
        let dead = dead || spawn.spawn_flags & SPAWN_FLAG_DEAD != 0;
        let cur = (t.health_max as f32 * spawn.health_percent / 100.0) as u32;
        f.set(
            UNIT_FIELD_HEALTH,
            if dead { 0 } else { cur.min(max_health) },
        );
        let cur_mana = (t.mana_max as f32 * spawn.mana_percent / 100.0) as u32;
        f.set(UNIT_FIELD_POWER1, cur_mana.min(mana));
        Some(f)
    }

    /**
     * @brief Draws id, level and model for a spawn, as `ChooseCreatureId`, `SelectLevel`,
     * `ChooseDisplayId` and `GetCreatureDisplayInfoRandomGender` do. Seeded by the spawn guid, so a spawn
     * looks the same every time the server starts; drawing from the oracle's stream is M5 work.
     */
    pub fn choose(&self, spawn: &CreatureSpawn) -> Option<Choice> {
        let mut rng = tw_common::rng::MtRand::from_u64(u64::from(spawn.guid));
        let ids: Vec<u32> = spawn.ids.iter().copied().filter(|&i| i != 0).collect();
        let entry = match ids.len() {
            0 => 1,
            n => ids[rng.urand(0, n as u32 - 1) as usize],
        };
        let t = self.templates.get(&entry)?;
        let (lmin, lmax) = (t.level_min.min(t.level_max), t.level_min.max(t.level_max));
        let level = if lmin == lmax {
            lmin
        } else {
            rng.urand(lmin, lmax)
        };
        let base: Vec<u32> = match self.addon(spawn.guid) {
            Some(a) if a.display_id != 0 => vec![a.display_id],
            _ => t.display_ids.iter().copied().filter(|&d| d != 0).collect(),
        };
        let mut display = match base.len() {
            0 => return None,
            n => base[rng.urand(0, n as u32 - 1) as usize],
        };
        if let Some((_, _, _, other)) = self.displays.get(&display).and_then(|m| m.addon)
            && other != 0
            && self.displays.get(&other).is_some_and(|m| m.addon.is_some())
            && rng.urand(0, 1) == 0
        {
            display = other;
        }
        Some(Choice {
            entry,
            level,
            display,
        })
    }

    /** @brief Movement speeds of a template (`Unit::UpdateSpeed` without auras). */
    pub fn speeds(t: &CreatureTemplate) -> [f32; 6] {
        let mut s = BASE_MOVE_SPEED;
        s[0] *= t.speed_walk;
        s[1] *= t.speed_run;
        s
    }

    /** @brief A standing creature's create block (`BuildCreateUpdateBlockForPlayer`, not a new object). */
    pub fn create_block(
        &self,
        spawn: &CreatureSpawn,
        entry: u32,
        fields: &Fields,
        ms_time: u32,
    ) -> Vec<u8> {
        use tw_kernel::fields::{NoRewrite, Viewer};
        use tw_proto::update::{MovementInfo, flag, kind};
        use tw_proto::update_block::{Block, Living, MovementBlock};
        let t = self.templates.get(&entry);
        let walk = t.is_some_and(|t| t.flags_extra & CREATURE_FLAG_EXTRA_ALWAYS_RUN == 0);
        let block = Block::Create {
            kind: kind::CREATE_OBJECT,
            guid: Self::unit_guid(entry, spawn.guid),
            type_id: type_id::UNIT,
            movement: MovementBlock {
                flags: flag::LIVING | flag::HAS_POSITION | flag::ALL,
                living: Some(Living {
                    info: MovementInfo {
                        flags: if walk { MOVEFLAG_WALK_MODE } else { 0 },
                        time: ms_time,
                        pos: spawn.pos,
                        ..MovementInfo::default()
                    },
                    speeds: t.map_or(BASE_MOVE_SPEED, Self::speeds),
                    spline: None,
                }),
                position: None,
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
        block.write(&mut w);
        w.into_bytes()
    }

    /**
     * @brief Whether a living player sees a creature at all (`IsVisibleInGridForPlayer`, the spirit-service
     * rule of `IsVisibleForOrDetect`, `SPAWN_FLAG_NOT_VISIBLE`). `waiting`: dead until its respawn time;
     * such a creature is hidden, one that spawns dead is shown as a corpse.
     */
    pub fn visible_to_living(
        &self,
        spawn: &CreatureSpawn,
        entry: u32,
        npc_flags: u32,
        waiting: bool,
        rewarded: &std::collections::BTreeSet<u32>,
    ) -> bool {
        let Some(t) = self.templates.get(&entry) else {
            return false;
        };
        t.flags_extra & CREATURE_FLAG_EXTRA_INVISIBLE == 0
            && (t.phase_quest_id == 0 || rewarded.contains(&t.phase_quest_id))
            && npc_flags & UNIT_NPC_FLAG_SPIRIT_SERVICE == 0
            && spawn.spawn_flags & SPAWN_FLAG_NOT_VISIBLE == 0
            && !waiting
    }

    /** @brief SMSG_CREATURE_QUERY_RESPONSE (`HandleCreatureQueryOpcode`, no locales). */
    pub fn query_response(&self, entry: u32) -> tw_proto::Packet {
        use tw_proto::opcodes::SMSG_CREATURE_QUERY_RESPONSE;
        let mut w = tw_proto::Writer::new();
        let Some(t) = self.templates.get(&entry) else {
            w.u32(entry | 0x8000_0000);
            return tw_proto::Packet::new(SMSG_CREATURE_QUERY_RESPONSE, w.into_bytes());
        };
        w.u32(entry)
            .cstring(&t.name)
            .u8(0)
            .u8(0)
            .u8(0)
            .cstring(&t.subname);
        w.u32(t.type_flags)
            .u32(t.creature_type)
            .u32(t.beast_family)
            .u32(t.rank)
            .u32(0)
            .u32(t.pet_spell_list_id)
            .u32(t.display_ids[0])
            .u8(t.civilian)
            .u8(t.racial_leader);
        tw_proto::Packet::new(SMSG_CREATURE_QUERY_RESPONSE, w.into_bytes())
    }
}

/**
 * @brief `LoadDefaultAuras`: casts each listed aura on the spawn (skipping ones it already has) and writes
 * the aura fields, aura state, shapeshift byte and a stance's power type.
 */
pub fn apply_default_auras(
    fields: &mut Fields,
    game: &tw_game::data::GameData,
    guid: u64,
    level: u32,
    auras: &[u32],
) -> tw_game::aura::UnitAuras {
    use unit::*;
    let ad = tw_game::aura::AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
    let mut ua = tw_game::aura::UnitAuras::new(guid, level, false);
    ua.power_type = fields.get(UNIT_FIELD_BYTES_0) >> 24;
    let before = ua.power_type;
    for &spell in auras {
        if game.spells.get(spell).is_none() || ua.holders.iter().any(|h| h.spell == spell) {
            continue;
        }
        ua.cast_self(&ad, spell, 0);
    }
    for (i, &v) in ua.field_aura.iter().enumerate() {
        fields.set(UNIT_FIELD_AURA + i as u16, v);
    }
    for (i, &v) in ua.field_flags.iter().enumerate() {
        fields.set(UNIT_FIELD_AURAFLAGS + i as u16, v);
    }
    for (i, &v) in ua.field_levels.iter().enumerate() {
        fields.set(UNIT_FIELD_AURALEVELS + i as u16, v);
    }
    for (i, &v) in ua.field_applications.iter().enumerate() {
        fields.set(UNIT_FIELD_AURAAPPLICATIONS + i as u16, v);
    }
    fields.set(UNIT_FIELD_AURASTATE, ua.aura_state);
    let b1 = fields.get(UNIT_FIELD_BYTES_1);
    fields.set(UNIT_FIELD_BYTES_1, (b1 & !0x00FF_0000) | ((ua.form & 0xFF) << 16));
    if ua.power_type != before {
        // SetPowerType: rage and energy start empty with their fixed maximum.
        let b0 = fields.get(UNIT_FIELD_BYTES_0);
        fields.set(UNIT_FIELD_BYTES_0, (b0 & 0x00FF_FFFF) | (ua.power_type << 24));
        match ua.power_type {
            1 => {
                fields.set(UNIT_FIELD_MAXPOWER1 + 1, 1000);
                fields.set(UNIT_FIELD_POWER1 + 1, 0);
            }
            3 => {
                fields.set(UNIT_FIELD_MAXPOWER1 + 3, 100);
                fields.set(UNIT_FIELD_POWER1 + 3, 0);
            }
            _ => {}
        }
    }
    ua
}
