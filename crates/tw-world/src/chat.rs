/*!
 * @brief Player chat as far as M4 goes: say, yell, emote, whisper and chat channels, with the packets of
 * `ChatHandler::BuildChatPacket` and `Channel`. Left for later: party/guild/raid chat, AFK/DND tags,
 * mutes, chat commands, Turtle's addon messages and the World/Global cross-faction channels.
 */

use tw_proto::opcodes as op;
use tw_proto::{Packet, Reader, Writer};

/** @brief Chat message types (`ChatMsg`). */
pub mod kind {
    pub const SAY: u32 = 0x00;
    pub const YELL: u32 = 0x05;
    pub const WHISPER: u32 = 0x06;
    pub const WHISPER_INFORM: u32 = 0x07;
    pub const EMOTE: u32 = 0x08;
    pub const CHANNEL: u32 = 0x0E;
}

/** @brief `LANG_UNIVERSAL`, `LANG_ORCISH`, `LANG_COMMON`, `LANG_ADDON`. */
pub const LANG_UNIVERSAL: u32 = 0;
const LANG_ORCISH: u32 = 1;
const LANG_COMMON: u32 = 7;
pub const LANG_ADDON: u32 = 0xFFFF_FFFF;

/** @brief Channel notices (`ChatNotify`). */
const CHAT_JOINED_NOTICE: u8 = 0x00;
const CHAT_LEFT_NOTICE: u8 = 0x01;
const CHAT_YOU_JOINED_NOTICE: u8 = 0x02;
const CHAT_YOU_LEFT_NOTICE: u8 = 0x03;
const CHAT_NOT_MEMBER_NOTICE: u8 = 0x05;
const CHAT_OWNER_CHANGED_NOTICE: u8 = 0x08;
const CHAT_MODE_CHANGE_NOTICE: u8 = 0x0C;
const CHAT_PLAYER_ALREADY_MEMBER_NOTICE: u8 = 0x17;
const CHAT_INVALID_NAME_NOTICE: u8 = 0x1B;

/** @brief Member flags (`ChannelMemberFlags`). */
const MEMBER_FLAG_OWNER: u8 = 0x01;
const MEMBER_FLAG_MODERATOR: u8 = 0x02;

/** @brief Channel flags (`ChannelFlags`). */
const CHANNEL_FLAG_CUSTOM: u32 = 0x01;
const CHANNEL_FLAG_TRADE: u32 = 0x04;
const CHANNEL_FLAG_NOT_LFG: u32 = 0x08;
const CHANNEL_FLAG_GENERAL: u32 = 0x10;
const CHANNEL_FLAG_CITY: u32 = 0x20;
const CHANNEL_FLAG_LFG: u32 = 0x40;
const CHANNEL_FLAG_NATIONAL: u32 = 0x100;

/** @brief `chat_channels.flags` bits (`ChannelDBCFlags`). */
const CHANNEL_DBC_FLAG_TRADE: u32 = 0x08;
const CHANNEL_DBC_FLAG_CITY_ONLY2: u32 = 0x20;
const CHANNEL_DBC_FLAG_LFG: u32 = 0x40000;

/** @brief A parsed CMSG_MESSAGECHAT. `to` is the whisper target or the channel name. */
#[derive(Clone, Debug, PartialEq)]
pub struct ChatIn {
    pub kind: u32,
    pub lang: u32,
    pub to: String,
    pub msg: String,
}

/** @brief Parses CMSG_MESSAGECHAT for the types M4 handles; None for others or a short packet. */
pub fn parse(body: &[u8]) -> Option<ChatIn> {
    let mut r = Reader::new(body);
    let kind = r.u32().ok()?;
    let lang = r.u32().ok()?;
    let to = match kind {
        kind::WHISPER | kind::CHANNEL => r.cstring().ok()?,
        kind::SAY | kind::YELL | kind::EMOTE => String::new(),
        _ => return None,
    };
    let msg = r.cstring().ok()?;
    Some(ChatIn {
        kind,
        lang,
        to,
        msg,
    })
}

/**
 * @brief The language a message goes out in: with two-side chat allowed (this server's setting) the
 * faction languages become universal, so the other faction reads them.
 */
pub fn effective_language(lang: u32) -> u32 {
    if lang == LANG_COMMON || lang == LANG_ORCISH {
        LANG_UNIVERSAL
    } else {
        lang
    }
}

/** @brief SMSG_MESSAGECHAT for say, yell, emote, whisper and whisper-inform (`BuildChatPacket`). */
pub fn message(kind: u32, lang: u32, sender: u64, text: &str, tag: u8) -> Packet {
    let mut w = Writer::new();
    w.u8(kind as u8).u32(lang).u64(sender);
    if matches!(kind, kind::SAY | kind::YELL) {
        w.u64(sender);
    }
    if !text.is_empty() {
        w.u32(text.len() as u32 + 1).cstring(text).u8(tag);
    }
    Packet::new(op::SMSG_MESSAGECHAT, w.into_bytes())
}

/** @brief SMSG_CHAT_PLAYER_NOT_FOUND. */
pub fn player_not_found(name: &str) -> Packet {
    let mut w = Writer::new();
    w.cstring(name);
    Packet::new(op::SMSG_CHAT_PLAYER_NOT_FOUND, w.into_bytes())
}

/** @brief A built-in channel from `chat_channels`: id, flags, name pattern ("General - %s"). */
#[derive(Clone, Debug)]
pub struct BuiltinChannel {
    pub id: u32,
    pub flags: u32,
    pub pattern: String,
    pub shortcut: String,
}

/** @brief `Channel::Channel`: the name a channel is known by, its flags, and whether it is built in. */
pub fn channel_identity(name: &str, builtins: &[BuiltinChannel]) -> (String, u32) {
    let (name, flags, _) = channel_kind(name, builtins);
    (name, flags)
}

/** @brief Name, flags and built-in (`IsConstant`) of a channel name. */
fn channel_kind(name: &str, builtins: &[BuiltinChannel]) -> (String, u32, bool) {
    let builtin = builtins.iter().find(|b| {
        let by_pattern = match b.pattern.split_once("%s") {
            None => b.pattern == name,
            Some((prefix, suffix)) => {
                name.len() >= prefix.len() + suffix.len()
                    && name.starts_with(prefix)
                    && name.ends_with(suffix)
            }
        };
        by_pattern || (!b.shortcut.is_empty() && b.shortcut == name)
    });
    if let Some(b) = builtin {
        let mut flags = CHANNEL_FLAG_GENERAL;
        if b.flags & CHANNEL_DBC_FLAG_TRADE != 0 {
            flags |= CHANNEL_FLAG_TRADE;
        }
        if b.flags & CHANNEL_DBC_FLAG_CITY_ONLY2 != 0 {
            flags |= CHANNEL_FLAG_CITY;
        }
        flags |= if b.flags & CHANNEL_DBC_FLAG_LFG != 0 {
            CHANNEL_FLAG_LFG
        } else {
            CHANNEL_FLAG_NOT_LFG
        };
        return (name.to_owned(), flags, true);
    }
    // normalizePlayerName: first letter upper case, the rest lower case.
    let mut chars = name.chars();
    let normal: String = chars
        .next()
        .map(|c| {
            c.to_uppercase()
                .chain(chars.flat_map(char::to_lowercase))
                .collect()
        })
        .unwrap_or_default();
    match normal.as_str() {
        "Ru" | "Welt" | "China" => (normal, CHANNEL_FLAG_NATIONAL, false),
        "World" | "English" => (normal, CHANNEL_FLAG_GENERAL, false),
        _ => (normal, CHANNEL_FLAG_CUSTOM, false),
    }
}

/** @brief A chat channel (`Channel`): members by GUID, as C++ keeps them, so notices go out in GUID order. */
#[derive(Clone, Debug)]
pub struct Channel {
    pub name: String,
    flags: u32,
    constant: bool,
    /** @brief Join and leave notices to the others (custom channels only). */
    announce: bool,
    owner: u64,
    /** @brief GUID -> (account, member flags). */
    members: std::collections::BTreeMap<u64, (u32, u8)>,
}

/** @brief Packets for accounts, in sending order. */
pub type Deliveries = Vec<(u32, Packet)>;

impl Channel {
    /** @brief A new, empty channel for a (raw) name. */
    pub fn new(name: &str, builtins: &[BuiltinChannel]) -> Self {
        let (name, flags, constant) = channel_kind(name, builtins);
        Self {
            name,
            // National channels return from the constructor before anything else is set.
            announce: !constant && flags & CHANNEL_FLAG_CUSTOM != 0,
            flags,
            constant,
            owner: 0,
            members: Default::default(),
        }
    }

    /** @brief Whether a player is on the channel. */
    pub fn is_on(&self, guid: u64) -> bool {
        self.members.contains_key(&guid)
    }

    /** @brief Whether nobody is left. */
    pub fn is_empty(&self) -> bool {
        self.members.is_empty()
    }

    /** @brief `SendToAll`. */
    fn to_all(&self, out: &mut Deliveries, packet: &Packet) {
        out.extend(self.members.values().map(|&(a, _)| (a, packet.clone())));
    }

    /** @brief `Channel::Join` without passwords and bans. */
    pub fn join(&mut self, guid: u64, account: u32) -> Deliveries {
        let mut out = Vec::new();
        if self.is_on(guid) {
            if !self.constant {
                let mut w = self.notice_writer(CHAT_PLAYER_ALREADY_MEMBER_NOTICE);
                w.u64(guid);
                out.push((
                    account,
                    Packet::new(op::SMSG_CHANNEL_NOTIFY, w.into_bytes()),
                ));
            }
            return out;
        }
        if self.announce {
            let mut w = self.notice_writer(CHAT_JOINED_NOTICE);
            w.u64(guid);
            self.to_all(
                &mut out,
                &Packet::new(op::SMSG_CHANNEL_NOTIFY, w.into_bytes()),
            );
        }
        self.members.insert(guid, (account, 0));
        out.push((account, you_joined(&self.name, self.flags)));
        if self.flags & CHANNEL_FLAG_CUSTOM != 0 && !self.constant && self.owner == 0 {
            let exclaim = self.members.len() > 1;
            self.set_owner(guid, exclaim, &mut out);
            if let Some(m) = self.members.get_mut(&guid) {
                m.1 |= MEMBER_FLAG_MODERATOR;
            }
        }
        out
    }

    /** @brief `Channel::Leave` with the "you left" notice. */
    pub fn leave(&mut self, guid: u64, account: u32) -> Deliveries {
        let mut out = Vec::new();
        let Some((_, flags)) = self.members.remove(&guid) else {
            out.push((account, not_member(&self.name)));
            return out;
        };
        out.push((account, you_left(&self.name)));
        if self.announce {
            let mut w = self.notice_writer(CHAT_LEFT_NOTICE);
            w.u64(guid);
            self.to_all(
                &mut out,
                &Packet::new(op::SMSG_CHANNEL_NOTIFY, w.into_bytes()),
            );
        }
        if flags & MEMBER_FLAG_OWNER != 0 {
            self.owner = 0;
            if let Some(&next) = self.members.keys().next() {
                self.set_owner(next, true, &mut out);
            }
        }
        out
    }

    /** @brief A member's message to everyone on the channel (`Channel::Say`); `honor_rank` shows as PvP rank. */
    pub fn say(
        &self,
        guid: u64,
        account: u32,
        lang: u32,
        text: &str,
        honor_rank: u8,
    ) -> Deliveries {
        if !self.is_on(guid) {
            return vec![(account, not_member(&self.name))];
        }
        let mut w = Writer::new();
        w.u8(kind::CHANNEL as u8)
            .u32(lang)
            .cstring(&self.name)
            .u32(u32::from(honor_rank))
            .u64(guid)
            .u32(text.len() as u32 + 1)
            .cstring(text)
            .u8(0);
        let mut out = Vec::new();
        self.to_all(&mut out, &Packet::new(op::SMSG_MESSAGECHAT, w.into_bytes()));
        out
    }

    /** @brief `Channel::SetOwner(guid, exclaim)` for players (general channels get no owner). */
    fn set_owner(&mut self, guid: u64, exclaim: bool, out: &mut Deliveries) {
        if self.flags & CHANNEL_FLAG_GENERAL != 0 {
            return;
        }
        if let Some(m) = self.members.get_mut(&self.owner) {
            m.1 &= !MEMBER_FLAG_OWNER;
        }
        self.owner = guid;
        let Some(m) = self.members.get_mut(&guid) else {
            return;
        };
        let old = m.1;
        m.1 |= MEMBER_FLAG_OWNER;
        let new = m.1;
        let mut w = self.notice_writer(CHAT_MODE_CHANGE_NOTICE);
        w.u64(guid).u8(old).u8(new);
        self.to_all(out, &Packet::new(op::SMSG_CHANNEL_NOTIFY, w.into_bytes()));
        if exclaim {
            let mut w = self.notice_writer(CHAT_OWNER_CHANGED_NOTICE);
            w.u64(guid);
            self.to_all(out, &Packet::new(op::SMSG_CHANNEL_NOTIFY, w.into_bytes()));
        }
    }

    /** @brief `MakeNotifyPacket`: notice type and channel name. */
    fn notice_writer(&self, kind: u8) -> Writer {
        let mut w = Writer::new();
        w.u8(kind).cstring(&self.name);
        w
    }
}

/** @brief Whether CMSG_JOIN_CHANNEL may create this name: it must start with a letter (or a non-ASCII byte). */
pub fn valid_channel_name(name: &str) -> bool {
    name.bytes()
        .next()
        .is_some_and(|b| b > 127 || b.is_ascii_alphabetic())
}

/** @brief SMSG_CHANNEL_NOTIFY "you joined" (`MakeYouJoined`). */
pub fn you_joined(name: &str, flags: u32) -> Packet {
    let mut w = Writer::new();
    w.u8(CHAT_YOU_JOINED_NOTICE).cstring(name).u32(flags).u32(0);
    Packet::new(op::SMSG_CHANNEL_NOTIFY, w.into_bytes())
}

/** @brief SMSG_CHANNEL_NOTIFY "you left" (`MakeYouLeft`). */
pub fn you_left(name: &str) -> Packet {
    notice(CHAT_YOU_LEFT_NOTICE, name)
}

/** @brief SMSG_CHANNEL_NOTIFY "not a member" (`MakeNotMember`). */
pub fn not_member(name: &str) -> Packet {
    notice(CHAT_NOT_MEMBER_NOTICE, name)
}

/** @brief SMSG_CHANNEL_NOTIFY "invalid name". */
pub fn invalid_name(name: &str) -> Packet {
    notice(CHAT_INVALID_NAME_NOTICE, name)
}

/** @brief A channel notice that carries only the channel name (`MakeNotifyPacket`). */
fn notice(kind: u8, name: &str) -> Packet {
    let mut w = Writer::new();
    w.u8(kind).cstring(name);
    Packet::new(op::SMSG_CHANNEL_NOTIFY, w.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn builtins() -> Vec<BuiltinChannel> {
        vec![
            BuiltinChannel {
                id: 1,
                flags: 3,
                pattern: "General - %s".into(),
                shortcut: "General".into(),
            },
            BuiltinChannel {
                id: 2,
                flags: 59,
                pattern: "Trade - %s".into(),
                shortcut: "Trade".into(),
            },
        ]
    }

    #[test]
    /** @brief Zone channels match their pattern; custom channels get normalised names. */
    fn channel_names() {
        let b = builtins();
        assert_eq!(
            channel_identity("General - Elwynn Forest", &b),
            ("General - Elwynn Forest".into(), 0x18)
        );
        assert_eq!(
            channel_identity("Trade - City", &b),
            ("Trade - City".into(), 0x10 | 0x04 | 0x20 | 0x08)
        );
        assert_eq!(channel_identity("mYcHan", &b), ("Mychan".into(), 1));
        assert_eq!(channel_identity("world", &b), ("World".into(), 0x10));
        assert!(!valid_channel_name("1abc"));
    }

    #[test]
    /** @brief Say carries the sender twice, whisper once; the text is length-prefixed and terminated. */
    fn say_layout() {
        let p = message(kind::SAY, 0, 5, "hi", 0);
        assert_eq!(p.body.len(), 1 + 4 + 8 + 8 + 4 + 3 + 1);
        let p = message(kind::WHISPER, 0, 5, "hi", 0);
        assert_eq!(p.body.len(), 1 + 4 + 8 + 4 + 3 + 1);
    }
}
