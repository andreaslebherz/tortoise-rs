/*!
 * @brief A player's update fields as far as M4 can fill them: what `Player::LoadFromDB` copies from the
 * `characters` row plus race data (`InitPlayerDisplayIds`, `SetFactionForRace`). Stats, skills, auras,
 * inventory, quests and honor are filled by their systems (M5/M6); until then those fields stay zero or
 * hold the stored value (health, power).
 */

use std::collections::HashMap;
use std::path::Path;

use tw_data::dbc::DbcFile;
use tw_db::mysql::prelude::Queryable;
use tw_db::mysql::{Pool, params};
use tw_kernel::fields::{Fields, type_id};
use tw_proto::update_fields::{object, unit};

/** @brief `TYPEMASK_OBJECT | TYPEMASK_UNIT | TYPEMASK_PLAYER`. */
const PLAYER_TYPE_MASK: u32 = 0x19;
/** @brief `UNIT_BYTE2_FLAG_UNK3 | UNIT_BYTE2_FLAG_UNK5`, set for every player. */
const PLAYER_BYTES2_FLAGS: u32 = 0x28;
/** @brief `UNIT_FLAG_PVP_ATTACKABLE`. */
const UNIT_FLAG_PVP_ATTACKABLE: u32 = 0x08;
/** @brief Default melee and ranged attack time without a weapon (ms). */
const BASE_ATTACK_TIME: f32 = 2000.0;
/** @brief `DEFAULT_WORLD_OBJECT_SIZE` and the default combat reach, used without display addon data. */
const DEFAULT_BOUNDING: f32 = 0.389;
const DEFAULT_COMBAT_REACH: f32 = 1.5;

/** @brief Race, class and model data from the DBC files and the world database. */
pub struct PlayerData {
    /** @brief Race id -> (faction template, male display, female display). */
    races: HashMap<u32, (u32, u32, u32)>,
    /** @brief Class id -> power type. */
    classes: HashMap<u32, u8>,
    /** @brief Display id -> scale (model scale x display scale). */
    display_scale: HashMap<u32, f32>,
    /** @brief Display id -> (bounding radius, combat reach). */
    display_addon: HashMap<u32, (f32, f32)>,
    /** @brief Level -> experience needed for the next level. */
    xp_for_level: HashMap<u32, u32>,
}

impl PlayerData {
    /** @brief XP needed for the next level (`player_xp_for_level`). */
    pub fn xp_for_level(&self, level: u32) -> u32 {
        self.xp_for_level.get(&level).copied().unwrap_or(0)
    }

    /** @brief ChrClasses power type. */
    pub fn class_power_type(&self, class: u8) -> u8 {
        self.classes.get(&u32::from(class)).copied().unwrap_or(0)
    }

    /** @brief Loads ChrRaces, ChrClasses, CreatureDisplayInfo, CreatureModelData and two world tables. */
    pub fn load(dbc_dir: &Path, world: &Pool) -> Result<Self, String> {
        let open = |name: &str| {
            let format = tw_data::dbc_formats::DBC_FILES
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, f)| *f)
                .ok_or_else(|| format!("no format for {name}"))?;
            DbcFile::open(dbc_dir.join(name), format).map_err(|e| format!("{name}: {e}"))
        };
        let races_dbc = open("ChrRaces.dbc")?;
        let races = (0..races_dbc.len())
            .map(|r| {
                (
                    races_dbc.u32(r, 0),
                    (
                        races_dbc.u32(r, 2),
                        races_dbc.u32(r, 4),
                        races_dbc.u32(r, 5),
                    ),
                )
            })
            .collect();
        let classes_dbc = open("ChrClasses.dbc")?;
        let classes = (0..classes_dbc.len())
            .map(|r| (classes_dbc.u32(r, 0), classes_dbc.u32(r, 3) as u8))
            .collect();
        let models = open("CreatureModelData.dbc")?;
        let model_scale: HashMap<u32, f32> = (0..models.len())
            .map(|r| (models.u32(r, 0), models.f32(r, 4)))
            .collect();
        let displays = open("CreatureDisplayInfo.dbc")?;
        let display_scale = (0..displays.len())
            .map(|r| {
                let scale = displays.f32(r, 4);
                let total = model_scale
                    .get(&displays.u32(r, 1))
                    .map_or(scale, |m| m * scale);
                (displays.u32(r, 0), if total > 0.0 { total } else { 1.0 })
            })
            .collect();
        let mut c = world.get_conn().map_err(|e| e.to_string())?;
        let display_addon = c
            .query_map(
                "SELECT display_id, bounding_radius, combat_reach FROM creature_display_info_addon",
                |(id, b, r): (u32, f32, f32)| (id, (b, r)),
            )
            .map_err(|e| e.to_string())?
            .into_iter()
            .collect();
        let xp_for_level = c
            .query_map(
                "SELECT lvl, xp_for_next_level FROM player_xp_for_level",
                |(l, x)| (l, x),
            )
            .map_err(|e| e.to_string())?
            .into_iter()
            .collect();
        Ok(Self {
            races,
            classes,
            display_scale,
            display_addon,
            xp_for_level,
        })
    }
}

/** @brief The `characters` columns M4 uses. */
#[derive(Clone, Debug, Default)]
pub struct PlayerRow {
    pub guid: u32,
    pub race: u8,
    pub class: u8,
    pub gender: u8,
    pub level: u8,
    pub xp: u32,
    pub money: u32,
    pub player_bytes: u32,
    pub player_bytes2: u32,
    pub player_flags: u32,
    pub explored_zones: String,
    pub watched_faction: i32,
    pub ammo_id: u32,
    pub action_bars: u8,
    pub drunk: u16,
    pub health: u32,
    pub power: [u32; 5],
}

/** @brief Reads one character's row; `None` when it does not exist. */
pub fn load_row(chars: &Pool, guid: u32) -> Result<Option<PlayerRow>, tw_db::mysql::Error> {
    let mut c = chars.get_conn()?;
    let row: Option<tw_db::mysql::Row> = c.exec_first(
        "SELECT guid, race, class, gender, level, xp, money, playerBytes, playerBytes2, playerFlags, exploredZones, \
         watchedFaction, ammoId, actionBars, drunk, health, power1, power2, power3, power4, power5 \
         FROM characters WHERE guid = :guid",
        params! { "guid" => guid },
    )?;
    Ok(row.map(|mut r| PlayerRow {
        guid: r.take(0).unwrap_or(0),
        race: r.take(1).unwrap_or(0),
        class: r.take(2).unwrap_or(0),
        gender: r.take(3).unwrap_or(0),
        level: r.take(4).unwrap_or(1),
        xp: r.take(5).unwrap_or(0),
        money: r.take(6).unwrap_or(0),
        player_bytes: r.take(7).unwrap_or(0),
        player_bytes2: r.take(8).unwrap_or(0),
        player_flags: r.take(9).unwrap_or(0),
        explored_zones: r
            .take::<Option<String>, _>(10)
            .flatten()
            .unwrap_or_default(),
        // Stored unsigned: 4294967295 means "none" (-1).
        watched_faction: r.take::<i64, _>(11).map_or(-1, |v| v as i32),
        ammo_id: r.take(12).unwrap_or(0),
        action_bars: r.take(13).unwrap_or(0),
        drunk: r.take(14).unwrap_or(0),
        health: r.take(15).unwrap_or(1),
        power: [
            r.take(16).unwrap_or(0),
            r.take(17).unwrap_or(0),
            r.take(18).unwrap_or(0),
            r.take(19).unwrap_or(0),
            r.take(20).unwrap_or(0),
        ],
    }))
}

/** @brief Space-separated numbers into consecutive fields (`_LoadIntoDataField`). */
fn load_into(fields: &mut Fields, text: &str, start: u16, count: u16) {
    for (i, word) in text.split_whitespace().take(usize::from(count)).enumerate() {
        fields.set(start + i as u16, word.parse().unwrap_or(0));
    }
}

/** @brief Builds a player's fields from its row. */
pub fn build_fields(row: &PlayerRow, data: &PlayerData) -> Fields {
    use unit::*;
    let mut f = Fields::new(type_id::PLAYER);
    f.set(object::OBJECT_FIELD_GUID, row.guid);
    f.set(object::OBJECT_FIELD_TYPE, PLAYER_TYPE_MASK);
    let power_type = data
        .classes
        .get(&u32::from(row.class))
        .copied()
        .unwrap_or(0);
    f.set(
        UNIT_FIELD_BYTES_0,
        u32::from(row.race)
            | u32::from(row.class) << 8
            | u32::from(row.gender) << 16
            | u32::from(power_type) << 24,
    );
    f.set(UNIT_FIELD_BYTES_2, PLAYER_BYTES2_FLAGS << 8);
    f.set(UNIT_FIELD_LEVEL, u32::from(row.level));
    f.set(PLAYER_XP, row.xp);
    f.set(
        PLAYER_NEXT_LEVEL_XP,
        data.xp_for_level
            .get(&u32::from(row.level))
            .copied()
            .unwrap_or(0),
    );
    load_into(
        &mut f,
        &row.explored_zones,
        PLAYER_EXPLORED_ZONES_1,
        PLAYER_EXPLORED_ZONES_END - PLAYER_EXPLORED_ZONES_1 + 1,
    );

    let (faction, male, female) = data
        .races
        .get(&u32::from(row.race))
        .copied()
        .unwrap_or((0, 0, 0));
    let display = if row.gender == 1 { female } else { male };
    let scale = data.display_scale.get(&display).copied().unwrap_or(1.0);
    f.set_f32(object::OBJECT_FIELD_SCALE_X, scale);
    f.set(UNIT_FIELD_DISPLAYID, display);
    f.set(UNIT_FIELD_NATIVEDISPLAYID, display);
    // Bounding radius and reach in the database are relative to the display's own scale.
    let (bounding, reach) = data
        .display_addon
        .get(&display)
        .copied()
        .unwrap_or((DEFAULT_BOUNDING, DEFAULT_COMBAT_REACH));
    f.set_f32(UNIT_FIELD_BOUNDINGRADIUS, bounding);
    f.set_f32(UNIT_FIELD_COMBATREACH, reach);
    f.set(UNIT_FIELD_FACTIONTEMPLATE, faction);

    f.set(PLAYER_FIELD_COINAGE, row.money);
    f.set(PLAYER_BYTES, row.player_bytes);
    f.set(PLAYER_BYTES_2, row.player_bytes2);
    f.set(
        PLAYER_BYTES_3,
        u32::from((row.drunk & 0xFFFE) | u16::from(row.gender)),
    );
    f.set(PLAYER_FLAGS, row.player_flags);
    f.set(
        PLAYER_FIELD_WATCHED_FACTION_INDEX,
        row.watched_faction as u32,
    );
    f.set(PLAYER_AMMO_ID, row.ammo_id);
    f.set(PLAYER_FIELD_BYTES, u32::from(row.action_bars) << 16);

    f.set(UNIT_FIELD_FLAGS, UNIT_FLAG_PVP_ATTACKABLE);
    for t in [
        UNIT_FIELD_BASEATTACKTIME,
        UNIT_FIELD_OFFHANDATTACKTIME,
        UNIT_FIELD_RANGEDATTACKTIME,
    ] {
        f.set_f32(t, BASE_ATTACK_TIME);
    }
    f.set_f32(UNIT_MOD_CAST_SPEED, 1.0);
    // Until stats exist, the stored values stand in for the maximums; rage and energy caps are fixed.
    f.set(UNIT_FIELD_HEALTH, row.health);
    f.set(UNIT_FIELD_MAXHEALTH, row.health);
    for (i, p) in row.power.iter().enumerate() {
        f.set(UNIT_FIELD_POWER1 + i as u16, *p);
    }
    f.set(UNIT_FIELD_MAXPOWER1, row.power[0]);
    f.set(UNIT_FIELD_MAXPOWER2, 1000);
    f.set(UNIT_FIELD_MAXPOWER4, 100);
    f
}

/** @brief Copies spell book state into the fields: skill slots and the two character point fields. */
pub fn apply_book(f: &mut Fields, book: &tw_game::spellbook::SpellBook) {
    use unit::*;
    for (k, s) in book.skills.iter().enumerate() {
        let base = PLAYER_SKILL_INFO_1_1 + 3 * k as u16;
        f.set(base, s.index);
        f.set(base + 1, s.value);
        f.set(base + 2, s.bonus);
    }
    f.set(PLAYER_CHARACTER_POINTS1, book.free_talent_points);
    f.set(PLAYER_CHARACTER_POINTS2, book.free_primary_professions);
}

/** @brief Item slot fields: GUIDs of the player's own slots, visible equipment, buyback prices and times. */
pub fn apply_inventory(f: &mut Fields, inv: &tw_game::inventory::Inventory) {
    use tw_game::inventory::*;
    use unit::*;
    const VISIBLE_STRIDE: u16 = 12;
    for slot in 0..KEYRING_SLOT_END {
        let Some(item) = inv.at(slot) else { continue };
        let field = if (BUYBACK_SLOT_START..BUYBACK_SLOT_END).contains(&slot) {
            PLAYER_FIELD_VENDORBUYBACK_SLOT_1 + 2 * u16::from(slot - BUYBACK_SLOT_START)
        } else {
            PLAYER_FIELD_INV_SLOT_HEAD + 2 * u16::from(slot)
        };
        f.set(field, item.guid);
        f.set(field + 1, ITEM_GUID_HIGH);
        if slot < EQUIPMENT_SLOT_END {
            let base = PLAYER_VISIBLE_ITEM_1_CREATOR + VISIBLE_STRIDE * u16::from(slot);
            f.set(base, item.creator);
            f.set(base + 1, 0);
            f.set(base + 2, item.visible_entry());
            f.set(base + 3, item.enchantment_id(0));
            f.set(base + 4, item.enchantment_id(1));
            let props = PLAYER_VISIBLE_ITEM_1_PROPERTIES + VISIBLE_STRIDE * u16::from(slot);
            f.set(props, item.random_property_id as u16 as u32);
            f.set(props + 1, 0);
        }
    }
    for i in 0..12u16 {
        f.set(PLAYER_FIELD_BUYBACK_PRICE_1 + i, inv.buyback_price[i as usize]);
        f.set(PLAYER_FIELD_BUYBACK_TIMESTAMP_1 + i, inv.buyback_time[i as usize]);
    }
}

/** @brief Quest log slots: quest id, counters and state, timer. */
pub fn apply_quest_log(f: &mut Fields, log: &tw_game::quest_log::QuestLog) {
    for (i, &(id, state, time)) in log.slots.iter().enumerate() {
        let base = unit::PLAYER_QUEST_LOG_1_1 + 3 * i as u16;
        f.set(base, id);
        f.set(base + 1, state);
        f.set(base + 2, time);
    }
}

/** @brief Default movement speeds of a player: walk, run, run back, swim, swim back, turn rate. */
pub const PLAYER_SPEEDS: [f32; 6] = crate::creature::BASE_MOVE_SPEED;

/**
 * @brief A player's create block: for its own client (SELF flag, all fields) or for another player's
 * (only the fields others see). `new_object`: sent while the player is being added to its map
 * (`Map::Add` sets `m_isNewObject` around that first visibility update), which makes it CREATE_OBJECT2.
 */
pub fn create_block(
    guid: u64,
    fields: &Fields,
    movement: &tw_proto::update::MovementInfo,
    is_self: bool,
    new_object: bool,
) -> Vec<u8> {
    use tw_kernel::fields::{NoRewrite, Viewer};
    use tw_proto::update::{flag, kind};
    use tw_proto::update_block::{Block, Living, MovementBlock};
    let self_flag = if is_self { flag::SELF } else { 0 };
    let block = Block::Create {
        kind: if new_object {
            kind::CREATE_OBJECT2
        } else {
            kind::CREATE_OBJECT
        },
        guid,
        type_id: type_id::PLAYER,
        movement: MovementBlock {
            flags: flag::LIVING | flag::HAS_POSITION | flag::ALL | self_flag,
            living: Some(Living {
                info: *movement,
                speeds: PLAYER_SPEEDS,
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
                is_self,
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

/** @brief The update packet that puts a player into its own client's world. */
pub fn self_create_packet(
    guid: u64,
    fields: &Fields,
    pos: [f32; 4],
    ms_time: u32,
) -> tw_proto::Packet {
    use tw_proto::update::{MovementInfo, UpdateData};
    let movement = MovementInfo {
        time: ms_time,
        pos,
        ..MovementInfo::default()
    };
    let mut data = UpdateData::default();
    data.add_block(create_block(guid, fields, &movement, true, false));
    data.packet(false)
}
