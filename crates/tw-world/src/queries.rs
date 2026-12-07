/*!
 * @brief Small status queries the client sends right after entering the world (raid locks, GM ticket, mail,
 * meeting stone), plus the few writes M4 needs (tutorial flags, position at logout). Answers follow the C++
 * handlers for a player without raid binds, tickets, groups or queues.
 */

use tw_db::mysql::prelude::Queryable;
use tw_db::mysql::{Pool, params};
use tw_proto::opcodes as op;
use tw_proto::{Packet, Writer};

/** @brief `GMTICKET_STATUS_DEFAULT`: no open ticket. */
const GMTICKET_STATUS_DEFAULT: u32 = 0x0A;
/** @brief `MEETINGSTONE_STATUS_NONE`. */
const MEETINGSTONE_STATUS_NONE: u8 = 5;
/** @brief `MAIL_CHECK_MASK_READ`. */
const MAIL_CHECK_MASK_READ: u8 = 0x01;

/** @brief SMSG_QUERY_TIME_RESPONSE: the server's unix time. */
pub fn query_time(unix_secs: i64) -> Packet {
    let mut w = Writer::new();
    w.u32(unix_secs as u32);
    Packet::new(op::SMSG_QUERY_TIME_RESPONSE, w.into_bytes())
}

/** @brief SMSG_RAID_INSTANCE_INFO without permanent binds (`Player::SendRaidInfo`). */
pub fn raid_instance_info() -> Packet {
    Packet::new(op::SMSG_RAID_INSTANCE_INFO, 0u32.to_le_bytes().to_vec())
}

/** @brief `HandleGMTicketGetTicketOpcode` without a ticket: the time, then "no ticket". */
pub fn gm_ticket_none(unix_secs: i64) -> [Packet; 2] {
    [
        query_time(unix_secs),
        Packet::new(
            op::SMSG_GMTICKET_GETTICKET,
            GMTICKET_STATUS_DEFAULT.to_le_bytes().to_vec(),
        ),
    ]
}

/** @brief MSG_QUERY_NEXT_MAIL_TIME: 0 with unread mail, else minus one day. */
pub fn next_mail_time(unread: bool) -> Packet {
    let value: f32 = if unread { 0.0 } else { -86400.0 };
    Packet::new(op::MSG_QUERY_NEXT_MAIL_TIME, value.to_le_bytes().to_vec())
}

/** @brief SMSG_MEETINGSTONE_SETQUEUE for a player in no LFG queue. */
pub fn meetingstone_none() -> Packet {
    let mut w = Writer::new();
    w.u32(0).u8(MEETINGSTONE_STATUS_NONE);
    Packet::new(op::SMSG_MEETINGSTONE_SETQUEUE, w.into_bytes())
}

/** @brief Unread mail as `MasterPlayer::UpdateNextMailTimeAndUnreads` counts it: delivered, unread, not expired. */
pub fn has_unread_mail(
    chars: &Pool,
    guid: u32,
    unix_secs: i64,
) -> Result<bool, tw_db::mysql::Error> {
    let n: Option<u64> = chars.get_conn()?.exec_first(
        "SELECT COUNT(*) FROM mail WHERE receiver = :guid AND deliver_time <= :now \
         AND (checked & :read) = 0 AND expire_time > :now",
        params! { "guid" => guid, "now" => unix_secs, "read" => MAIL_CHECK_MASK_READ },
    )?;
    Ok(n.unwrap_or(0) > 0)
}

/** @brief Quests a character has turned in. */
pub fn rewarded_quests(
    chars: &Pool,
    guid: u32,
) -> Result<std::collections::BTreeSet<u32>, tw_db::mysql::Error> {
    Ok(chars
        .get_conn()?
        .exec(
            "SELECT quest FROM character_queststatus WHERE guid = :guid AND rewarded = 1",
            params! { "guid" => guid },
        )?
        .into_iter()
        .collect())
}

/** @brief Sets one tutorial bit (`HandleTutorialFlagOpcode`); false for an out-of-range flag. */
pub fn set_tutorial_flag(flags: &mut [u32; 8], flag: u32) -> bool {
    let word = (flag / 32) as usize;
    if word >= flags.len() {
        return false;
    }
    flags[word] |= 1 << (flag % 32);
    true
}

/** @brief Writes an account's tutorial flags (`SaveTutorialsData`, update or insert in one statement). */
pub fn save_tutorials(
    chars: &Pool,
    account: u32,
    flags: &[u32; 8],
) -> Result<(), tw_db::mysql::Error> {
    chars.get_conn()?.exec_drop(
        "INSERT INTO character_tutorial (account, tut0, tut1, tut2, tut3, tut4, tut5, tut6, tut7) \
         VALUES (:a, :t0, :t1, :t2, :t3, :t4, :t5, :t6, :t7) ON DUPLICATE KEY UPDATE \
         tut0 = :t0, tut1 = :t1, tut2 = :t2, tut3 = :t3, tut4 = :t4, tut5 = :t5, tut6 = :t6, tut7 = :t7",
        params! {
            "a" => account, "t0" => flags[0], "t1" => flags[1], "t2" => flags[2], "t3" => flags[3],
            "t4" => flags[4], "t5" => flags[5], "t6" => flags[6], "t7" => flags[7],
        },
    )
}

/** @brief Saves where a character stands; the rest of `Player::SaveToDB` comes with the systems it saves. */
pub fn save_position(
    chars: &Pool,
    guid: u32,
    pos: [f32; 4],
    zone: u32,
) -> Result<(), tw_db::mysql::Error> {
    chars.get_conn()?.exec_drop(
        "UPDATE characters SET position_x = :x, position_y = :y, position_z = :z, orientation = :o, \
         zone = :zone WHERE guid = :guid",
        params! { "x" => pos[0], "y" => pos[1], "z" => pos[2], "o" => pos[3], "zone" => zone, "guid" => guid },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief Flag 33 is word 1 bit 1; flag 256 is past the eight words and ignored. */
    fn tutorial_bits() {
        let mut f = [0u32; 8];
        assert!(set_tutorial_flag(&mut f, 33));
        assert_eq!(f[1], 2);
        assert!(!set_tutorial_flag(&mut f, 256));
    }

    #[test]
    /** @brief No unread mail: -86400.0 as little-endian float. */
    fn mail_time_bytes() {
        assert_eq!(next_mail_time(false).body, (-86400.0f32).to_le_bytes());
    }
}
