/*!
 * @brief `SMSG_CHAR_ENUM`: the character list, built as `WorldSession::HandleCharEnum` and
 * `Player::BuildEnumData` build it.
 */

use std::collections::HashMap;

use tw_db::mysql::prelude::Queryable;
use tw_db::mysql::{Pool, params};
use tw_proto::opcodes::SMSG_CHAR_ENUM;
use tw_proto::{Packet, Writer};

/** @brief Player flags read for the list (`PlayerFlags`). */
const PLAYER_FLAGS_GHOST: u32 = 0x10;
const PLAYER_FLAGS_HIDE_HELM: u32 = 0x400;
const PLAYER_FLAGS_HIDE_CLOAK: u32 = 0x800;
/** @brief Character list flags (`CharacterFlags`). */
const CHARACTER_FLAG_LOCKED_FOR_TRANSFER: u32 = 0x4;
const CHARACTER_FLAG_HIDE_HELM: u32 = 0x400;
const CHARACTER_FLAG_HIDE_CLOAK: u32 = 0x800;
const CHARACTER_FLAG_GHOST: u32 = 0x2000;
const CHARACTER_FLAG_RENAME: u32 = 0x4000;
/** @brief At-login flags (`AtLoginFlags`). */
const AT_LOGIN_RENAME: u32 = 0x01;
const AT_LOGIN_FIRST: u32 = 0x20;
/** @brief Equipment slots shown in the list: 19 worn slots plus the first bag (`INVENTORY_SLOT_BAG_START + 1`). */
const LIST_SLOTS: usize = 20;
/** @brief High part of a player GUID (`HIGHGUID_PLAYER`). */
const HIGHGUID_PLAYER: u64 = 0x0000;

/** @brief One row of the C++ enum query (columns in its order). */
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterRow {
    pub guid: u32,
    pub name: String,
    pub race: u8,
    pub class: u8,
    pub gender: u8,
    pub player_bytes: u32,
    pub player_bytes2: u32,
    pub level: u8,
    pub zone: u32,
    pub map: u32,
    pub pos: [f32; 3],
    pub guild: u32,
    pub player_flags: u32,
    pub at_login: u32,
    pub equipment_cache: String,
    pub mortality_status: u8,
    pub active: u8,
}

/** @brief Static data the list needs: valid race/class pairs and item display/inventory types. */
pub trait EnumData {
    /** @brief Whether `playercreateinfo` has the race/class pair. */
    fn valid_race_class(&self, race: u8, class: u8) -> bool;
    /** @brief (display id, inventory type) of an item template. */
    fn item_visual(&self, entry: u32) -> Option<(u32, u8)>;
}

/** @brief Static data loaded from the world database. */
pub struct WorldEnumData {
    race_class: std::collections::HashSet<(u8, u8)>,
    items: HashMap<u32, (u32, u8)>,
}

impl WorldEnumData {
    /** @brief Loads race/class pairs and item visuals from the world database. */
    pub fn load(world: &Pool) -> Result<Self, tw_db::mysql::Error> {
        let mut c = world.get_conn()?;
        let race_class = c
            .query("SELECT race, class FROM playercreateinfo")?
            .into_iter()
            .collect();
        let items = c
            .query_map(
                "SELECT entry, display_id, inventory_type FROM item_template",
                |(e, d, t)| (e, (d, t)),
            )?
            .into_iter()
            .collect();
        Ok(Self { race_class, items })
    }
}

impl EnumData for WorldEnumData {
    fn valid_race_class(&self, race: u8, class: u8) -> bool {
        self.race_class.contains(&(race, class))
    }
    fn item_visual(&self, entry: u32) -> Option<(u32, u8)> {
        self.items.get(&entry).copied()
    }
}

/** @brief The C++ enum query (up to 10 characters, by guid). */
pub fn load_rows(chars: &Pool, account: u32) -> Result<Vec<CharacterRow>, tw_db::mysql::Error> {
    let mut c = chars.get_conn()?;
    let rows: Vec<tw_db::mysql::Row> = c.exec(
        "SELECT characters.guid, characters.name, characters.race, characters.class, characters.gender, \
         characters.playerBytes, characters.playerBytes2, characters.level, characters.zone, characters.map, \
         characters.position_x, characters.position_y, characters.position_z, guild_member.guildid, \
         characters.playerFlags, characters.at_login, characters.equipmentCache, characters.mortality_status, \
         characters.active FROM characters LEFT JOIN guild_member ON characters.guid = guild_member.guid \
         WHERE characters.account = :account ORDER BY characters.guid LIMIT 0,10",
        params! { "account" => account },
    )?;
    Ok(rows
        .into_iter()
        .map(|mut r| CharacterRow {
            guid: r.take(0).unwrap_or(0),
            name: r.take(1).unwrap_or_default(),
            race: r.take(2).unwrap_or(0),
            class: r.take(3).unwrap_or(0),
            gender: r.take(4).unwrap_or(0),
            player_bytes: r.take(5).unwrap_or(0),
            player_bytes2: r.take(6).unwrap_or(0),
            level: r.take(7).unwrap_or(0),
            zone: r.take(8).unwrap_or(0),
            map: r.take(9).unwrap_or(0),
            pos: [
                r.take(10).unwrap_or(0.0),
                r.take(11).unwrap_or(0.0),
                r.take(12).unwrap_or(0.0),
            ],
            guild: r.take::<Option<u32>, _>(13).flatten().unwrap_or(0),
            player_flags: r.take(14).unwrap_or(0),
            at_login: r.take(15).unwrap_or(0),
            equipment_cache: r
                .take::<Option<String>, _>(16)
                .flatten()
                .unwrap_or_default(),
            mortality_status: r.take(17).unwrap_or(0),
            active: r.take(18).unwrap_or(1),
        })
        .collect())
}

/** @brief Builds the list; inactive characters and invalid race/class pairs are left out, as in C++. */
pub fn build(rows: &[CharacterRow], data: &dyn EnumData) -> Packet {
    let mut body = Writer::new();
    let mut count = 0u8;
    for row in rows.iter().filter(|r| r.active != 0) {
        if !data.valid_race_class(row.race, row.class) {
            continue;
        }
        count += 1;
        let mut flags = 0;
        if row.player_flags & PLAYER_FLAGS_HIDE_HELM != 0 {
            flags |= CHARACTER_FLAG_HIDE_HELM;
        }
        if row.player_flags & PLAYER_FLAGS_HIDE_CLOAK != 0 {
            flags |= CHARACTER_FLAG_HIDE_CLOAK;
        }
        if row.player_flags & PLAYER_FLAGS_GHOST != 0 {
            flags |= CHARACTER_FLAG_GHOST;
        }
        if row.at_login & AT_LOGIN_RENAME != 0 {
            flags |= CHARACTER_FLAG_RENAME;
        }
        if row.mortality_status == 3 {
            flags |= CHARACTER_FLAG_LOCKED_FOR_TRANSFER;
        }
        let pb = row.player_bytes;
        body.u64((HIGHGUID_PLAYER << 48) | u64::from(row.guid))
            .cstring(&row.name)
            .u8(row.race)
            .u8(row.class)
            .u8(row.gender)
            .u8(pb as u8)
            .u8((pb >> 8) as u8)
            .u8((pb >> 16) as u8)
            .u8((pb >> 24) as u8)
            .u8(row.player_bytes2 as u8)
            .u8(row.level)
            .u32(row.zone)
            .u32(row.map)
            .f32(row.pos[0])
            .f32(row.pos[1])
            .f32(row.pos[2])
            .u32(row.guild)
            .u32(flags)
            .u8(u8::from(row.at_login & AT_LOGIN_FIRST != 0))
            // pet display, level, family: the C++ query selects 0 for the pet entry, so these stay 0
            .u32(0)
            .u32(0)
            .u32(0);
        let cache: Vec<u32> = row
            .equipment_cache
            .split(' ')
            .map(|t| t.parse().unwrap_or(0))
            .collect();
        for slot in 0..LIST_SLOTS {
            let entry = cache.get(slot * 2).copied().unwrap_or(0);
            let (display, inv) = data.item_visual(entry).unwrap_or((0, 0));
            body.u32(display).u8(inv);
        }
    }
    let mut out = Writer::new();
    out.u8(count).bytes(&body.into_bytes());
    Packet::new(SMSG_CHAR_ENUM, out.into_bytes())
}
