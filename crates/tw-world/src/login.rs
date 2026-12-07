/*!
 * @brief The first packets of `WorldSession::HandlePlayerLogin` that come straight from the database:
 * world position, account data times, message of the day, rest start, bind point, tutorial flags, action
 * buttons. Spells, factions and the player object follow with the systems that produce them.
 */

use tw_db::mysql::prelude::Queryable;
use tw_db::mysql::{Pool, params};
use tw_proto::opcodes as op;
use tw_proto::{Packet, Writer};

/** @brief `CHAT_MSG_SYSTEM`. */
const CHAT_MSG_SYSTEM: u8 = 0x0A;
/** @brief Action bar slots (`MAX_ACTION_BUTTONS`). */
pub const MAX_ACTION_BUTTONS: usize = 120;

/** @brief Where a character is and where its hearthstone leads. */
#[derive(Clone, Debug, PartialEq)]
pub struct LoginRow {
    pub map: u32,
    pub pos: [f32; 3],
    pub orientation: f32,
    pub home_map: u32,
    pub home_area: u32,
    pub home_pos: [f32; 3],
}

/** @brief Position and home bind of a character; `None` when it does not exist. */
pub fn load_login_row(chars: &Pool, guid: u32) -> Result<Option<LoginRow>, tw_db::mysql::Error> {
    let mut c = chars.get_conn()?;
    let row: Option<(u32, f32, f32, f32, f32)> = c.exec_first(
        "SELECT map, position_x, position_y, position_z, orientation FROM characters WHERE guid = :guid",
        params! { "guid" => guid },
    )?;
    let Some((map, x, y, z, orientation)) = row else {
        return Ok(None);
    };
    let home: Option<(u32, u32, f32, f32, f32)> = c.exec_first(
        "SELECT map, zone, position_x, position_y, position_z FROM character_homebind WHERE guid = :guid",
        params! { "guid" => guid },
    )?;
    // C++ creates a missing home bind from the character's position; the area id then needs the terrain.
    let (home_map, home_area, hx, hy, hz) = home.unwrap_or((map, 0, x, y, z));
    Ok(Some(LoginRow {
        map,
        pos: [x, y, z],
        orientation,
        home_map,
        home_area,
        home_pos: [hx, hy, hz],
    }))
}

/** @brief Tutorial flags of an account (`LoadTutorialsData`); zeros when it has none. */
pub fn load_tutorials(chars: &Pool, account: u32) -> Result<[u32; 8], tw_db::mysql::Error> {
    let mut c = chars.get_conn()?;
    let row: Option<tw_db::mysql::Row> = c.exec_first(
        "SELECT tut0, tut1, tut2, tut3, tut4, tut5, tut6, tut7 FROM character_tutorial WHERE account = :account",
        params! { "account" => account },
    )?;
    let mut flags = [0u32; 8];
    if let Some(mut row) = row {
        for (i, flag) in flags.iter_mut().enumerate() {
            *flag = row.take(i).unwrap_or(0);
        }
    }
    Ok(flags)
}

/** @brief Action bar of a character: (button, action, type) rows. */
pub fn load_actions(chars: &Pool, guid: u32) -> Result<Vec<(u8, u32, u8)>, tw_db::mysql::Error> {
    chars.get_conn()?.exec(
        "SELECT button, action, type FROM character_action WHERE guid = :guid ORDER BY button",
        params! { "guid" => guid },
    )
}

/** @brief SMSG_LOGIN_VERIFY_WORLD. */
pub fn verify_world(row: &LoginRow) -> Packet {
    let mut w = Writer::new();
    w.u32(row.map)
        .f32(row.pos[0])
        .f32(row.pos[1])
        .f32(row.pos[2])
        .f32(row.orientation);
    Packet::new(op::SMSG_LOGIN_VERIFY_WORLD, w.into_bytes())
}

/** @brief SMSG_ACCOUNT_DATA_TIMES: the 1.12 server stores no account data, so all 32 times are zero. */
pub fn account_data_times() -> Packet {
    Packet::new(op::SMSG_ACCOUNT_DATA_TIMES, vec![0; 128])
}

/** @brief A system chat line (`ChatHandler::PSendSysMessage`). */
pub fn system_message(text: &str) -> Packet {
    let mut w = Writer::new();
    // type, language, sender guid, text length with terminator, text, chat tag
    w.u8(CHAT_MSG_SYSTEM)
        .u32(0)
        .u64(0)
        .u32(text.len() as u32 + 1)
        .cstring(text)
        .u8(0);
    Packet::new(op::SMSG_MESSAGECHAT, w.into_bytes())
}

/** @brief The message of the day as system lines: `@` separates lines, empty lines are skipped. */
pub fn motd(text: &str) -> Vec<Packet> {
    text.split('@')
        .filter(|line| !line.is_empty())
        .map(system_message)
        .collect()
}

/** @brief SMSG_SET_REST_START (always 0 in C++). */
pub fn rest_start() -> Packet {
    Packet::new(op::SMSG_SET_REST_START, vec![0; 4])
}

/** @brief SMSG_BINDPOINTUPDATE. */
pub fn bind_point(row: &LoginRow) -> Packet {
    let mut w = Writer::new();
    w.f32(row.home_pos[0])
        .f32(row.home_pos[1])
        .f32(row.home_pos[2])
        .u32(row.home_map)
        .u32(row.home_area);
    Packet::new(op::SMSG_BINDPOINTUPDATE, w.into_bytes())
}

/** @brief SMSG_TUTORIAL_FLAGS. */
pub fn tutorial_flags(flags: &[u32; 8]) -> Packet {
    let mut w = Writer::new();
    for flag in flags {
        w.u32(*flag);
    }
    Packet::new(op::SMSG_TUTORIAL_FLAGS, w.into_bytes())
}

/**
 * @brief SMSG_ACTION_BUTTONS: one u32 per slot, action in the low 24 bits and type in the high 8.
 * Rows whose action fails validation must be left out by the caller (C++ marks them deleted).
 */
pub fn action_buttons(rows: &[(u8, u32, u8)]) -> Packet {
    let mut slots = [0u32; MAX_ACTION_BUTTONS];
    for &(button, action, kind) in rows {
        if let Some(slot) = slots.get_mut(button as usize) {
            *slot = (action & 0x00FF_FFFF) | (u32::from(kind) << 24);
        }
    }
    let mut w = Writer::new();
    for slot in slots {
        w.u32(slot);
    }
    Packet::new(op::SMSG_ACTION_BUTTONS, w.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief The MOTD splits on '@' and the chat line has the captured layout. */
    fn motd_lines() {
        let lines = motd("@Hello@@World@");
        assert_eq!(lines.len(), 2);
        assert_eq!(
            lines[0].body,
            [
                &[0x0A, 0, 0, 0, 0][..],
                &[0; 8],
                &[6, 0, 0, 0],
                b"Hello\0",
                &[0]
            ]
            .concat()
        );
    }

    #[test]
    /** @brief Buttons pack action and type; out-of-range slots are ignored. */
    fn buttons() {
        let p = action_buttons(&[(0, 6603, 0), (2, 0x80, 128), (200, 1, 0)]);
        assert_eq!(p.body.len(), 480);
        assert_eq!(&p.body[0..4], &6603u32.to_le_bytes());
        assert_eq!(&p.body[8..12], &0x8000_0080u32.to_le_bytes());
    }
}
