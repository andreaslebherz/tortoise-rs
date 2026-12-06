/*!
 * @brief Auth messages of the 1.12 login protocol, both directions, little-endian and packed as in C++.
 */

use std::io::{self, Read};

use num_bigint::BigUint;

use crate::bignum::{from_le, to_le_min, to_le_padded};
use crate::srp6::VERSION_CHALLENGE;

/** @brief Command bytes. */
pub mod cmd {
    pub const LOGON_CHALLENGE: u8 = 0x00;
    pub const LOGON_PROOF: u8 = 0x01;
    pub const RECONNECT_CHALLENGE: u8 = 0x02;
    pub const RECONNECT_PROOF: u8 = 0x03;
    pub const REALM_LIST: u8 = 0x10;
}

/** @brief Result codes the client understands (`AuthResult`). */
pub mod result {
    pub const SUCCESS: u8 = 0x00;
    pub const FAIL_BANNED: u8 = 0x03;
    pub const FAIL_UNKNOWN_ACCOUNT: u8 = 0x04;
    pub const FAIL_INCORRECT_PASSWORD: u8 = 0x05;
    pub const FAIL_DB_BUSY: u8 = 0x08;
    pub const FAIL_VERSION_INVALID: u8 = 0x09;
    pub const FAIL_SUSPENDED: u8 = 0x0C;
}

/** @brief Realm flags. */
pub mod realm_flag {
    pub const INVALID: u8 = 0x01;
    pub const OFFLINE: u8 = 0x02;
    pub const SPECIFY_BUILD: u8 = 0x04;
    pub const NEW_PLAYERS: u8 = 0x20;
    pub const RECOMMENDED: u8 = 0x40;
}

/** @brief Logon or reconnect challenge sent by the client. */
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Challenge {
    pub build: u16,
    pub version: [u8; 3],
    pub platform: [u8; 4],
    pub os: [u8; 4],
    pub country: [u8; 4],
    pub login: String,
}

impl Challenge {
    /** @brief Reads the rest of a challenge after its command byte. */
    pub fn read(stream: &mut impl Read) -> io::Result<Self> {
        let mut head = [0u8; 3];
        stream.read_exact(&mut head)?;
        let size = u16::from_le_bytes([head[1], head[2]]) as usize;
        if size < 31 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "challenge too short",
            ));
        }
        let mut body = vec![0u8; size];
        stream.read_exact(&mut body)?;
        let name_len = (body[29] as usize).min(size - 30);
        let raw_name = &body[30..30 + name_len];
        let name_end = raw_name
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(raw_name.len());
        Ok(Self {
            version: [body[4], body[5], body[6]],
            build: u16::from_le_bytes([body[7], body[8]]),
            platform: body[9..13].try_into().expect("4 bytes"),
            os: body[13..17].try_into().expect("4 bytes"),
            country: body[17..21].try_into().expect("4 bytes"),
            login: String::from_utf8_lossy(&raw_name[..name_end]).into_owned(),
        })
    }

    /** @brief Encodes the challenge as the 1.12 client sends it (used by the test client). */
    pub fn encode(&self, command: u8) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(b"WoW\0");
        body.extend_from_slice(&self.version);
        body.extend_from_slice(&self.build.to_le_bytes());
        body.extend_from_slice(&self.platform);
        body.extend_from_slice(&self.os);
        body.extend_from_slice(&self.country);
        body.extend_from_slice(&0u32.to_le_bytes());
        body.extend_from_slice(&[127, 0, 0, 1]);
        body.push(self.login.len() as u8);
        body.extend_from_slice(self.login.as_bytes());
        let mut out = vec![command, 3];
        out.extend_from_slice(&(body.len() as u16).to_le_bytes());
        out.extend_from_slice(&body);
        out
    }

    /** @brief Locale name as the C++ server derives it: the country code bytes reversed ("enGB"). */
    pub fn locale_name(&self) -> String {
        self.country.iter().rev().map(|&c| c as char).collect()
    }
}

/** @brief A four-byte code (`os`, `platform`) as the C++ server stores it: bytes up to the first NUL. */
pub fn fourcc_text(code: &[u8; 4]) -> String {
    let end = code.iter().position(|&c| c == 0).unwrap_or(4);
    String::from_utf8_lossy(&code[..end]).into_owned()
}

/** @brief Logon proof sent by the client. */
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogonProof {
    pub a: [u8; 32],
    pub m1: [u8; 20],
    pub crc: [u8; 20],
    pub security_flags: u8,
}

impl LogonProof {
    /** @brief Reads the rest of a proof after its command byte; skips PIN data the server never asked for. */
    pub fn read(stream: &mut impl Read) -> io::Result<Self> {
        let mut buf = [0u8; 74];
        stream.read_exact(&mut buf)?;
        let proof = Self {
            a: buf[0..32].try_into().expect("32 bytes"),
            m1: buf[32..52].try_into().expect("20 bytes"),
            crc: buf[52..72].try_into().expect("20 bytes"),
            security_flags: buf[73],
        };
        if proof.security_flags != 0 {
            let mut pin = [0u8; 36];
            stream.read_exact(&mut pin)?;
        }
        Ok(proof)
    }

    /** @brief Encodes the proof as the client sends it. */
    pub fn encode(&self) -> Vec<u8> {
        let mut out = vec![cmd::LOGON_PROOF];
        out.extend_from_slice(&self.a);
        out.extend_from_slice(&self.m1);
        out.extend_from_slice(&self.crc);
        out.push(0);
        out.push(self.security_flags);
        out
    }
}

/** @brief Reconnect proof sent by the client. */
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReconnectProof {
    pub r1: [u8; 16],
    pub r2: [u8; 20],
    pub r3: [u8; 20],
}

impl ReconnectProof {
    /** @brief Reads the rest of a reconnect proof after its command byte. */
    pub fn read(stream: &mut impl Read) -> io::Result<Self> {
        let mut buf = [0u8; 57];
        stream.read_exact(&mut buf)?;
        Ok(Self {
            r1: buf[0..16].try_into().expect("16 bytes"),
            r2: buf[16..36].try_into().expect("20 bytes"),
            r3: buf[36..56].try_into().expect("20 bytes"),
        })
    }

    /** @brief Encodes the reconnect proof as the client sends it. */
    pub fn encode(&self) -> Vec<u8> {
        let mut out = vec![cmd::RECONNECT_PROOF];
        out.extend_from_slice(&self.r1);
        out.extend_from_slice(&self.r2);
        out.extend_from_slice(&self.r3);
        out.push(0);
        out
    }
}

/** @brief Successful logon challenge reply: B, g, N, s, version challenge, no PIN prompt. */
pub fn challenge_ok(big_b: &BigUint, g: &BigUint, n: &BigUint, s: &BigUint) -> Vec<u8> {
    let mut out = vec![cmd::LOGON_CHALLENGE, 0, result::SUCCESS];
    out.extend_from_slice(&to_le_padded(big_b, 32));
    let g_bytes = to_le_min(g);
    out.push(g_bytes.len() as u8);
    out.extend_from_slice(&g_bytes);
    out.push(32);
    out.extend_from_slice(&to_le_padded(n, 32));
    out.extend_from_slice(&to_le_min(s));
    out.extend_from_slice(&VERSION_CHALLENGE);
    out.push(0);
    out
}

/** @brief Failed logon challenge reply. */
pub fn challenge_fail(code: u8) -> Vec<u8> {
    vec![cmd::LOGON_CHALLENGE, 0, code]
}

/** @brief Successful proof reply carrying M2. */
pub fn proof_ok(m2: &[u8; 20]) -> Vec<u8> {
    let mut out = vec![cmd::LOGON_PROOF, result::SUCCESS];
    out.extend_from_slice(m2);
    out.extend_from_slice(&0u32.to_le_bytes());
    out
}

/** @brief Failed proof reply. */
pub fn proof_fail(code: u8) -> Vec<u8> {
    vec![cmd::LOGON_PROOF, code]
}

/** @brief Reconnect challenge reply with the 16-byte server challenge. */
pub fn reconnect_challenge(challenge: &BigUint) -> Vec<u8> {
    let mut out = vec![cmd::RECONNECT_CHALLENGE, 0];
    out.extend_from_slice(&to_le_padded(challenge, 16));
    out.extend_from_slice(&VERSION_CHALLENGE);
    out
}

/** @brief Reconnect proof reply. */
pub fn reconnect_result(code: u8) -> Vec<u8> {
    vec![cmd::RECONNECT_PROOF, code]
}

/** @brief One realm as listed to the client. */
#[derive(Debug, Clone, PartialEq)]
pub struct RealmEntry {
    pub icon: u32,
    pub flags: u8,
    pub name: String,
    pub address: String,
    pub population: f32,
    pub characters: u8,
    pub timezone: u8,
}

/** @brief Realm list reply: header, body size, realms, trailing 0x0002 as the C++ server sends it. */
pub fn realm_list(realms: &[RealmEntry]) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&0u32.to_le_bytes());
    body.push(realms.len() as u8);
    for r in realms {
        body.extend_from_slice(&r.icon.to_le_bytes());
        body.push(r.flags);
        body.extend_from_slice(r.name.as_bytes());
        body.push(0);
        body.extend_from_slice(r.address.as_bytes());
        body.push(0);
        body.extend_from_slice(&r.population.to_le_bytes());
        body.push(r.characters);
        body.push(r.timezone);
        body.push(0);
    }
    body.extend_from_slice(&2u16.to_le_bytes());
    let mut out = vec![cmd::REALM_LIST];
    out.extend_from_slice(&(body.len() as u16).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

/** @brief Parsed challenge reply, as the test client sees it. */
pub struct ChallengeReply {
    pub result: u8,
    pub big_b: BigUint,
    pub s: BigUint,
}

/** @brief Reads a logon challenge reply (test client side). */
pub fn read_challenge_reply(stream: &mut impl Read) -> io::Result<ChallengeReply> {
    let mut head = [0u8; 3];
    stream.read_exact(&mut head)?;
    if head[2] != result::SUCCESS {
        return Ok(ChallengeReply {
            result: head[2],
            big_b: BigUint::default(),
            s: BigUint::default(),
        });
    }
    let mut b = [0u8; 32];
    stream.read_exact(&mut b)?;
    let mut len = [0u8; 1];
    stream.read_exact(&mut len)?;
    let mut g = vec![0u8; len[0] as usize];
    stream.read_exact(&mut g)?;
    stream.read_exact(&mut len)?;
    let mut n = vec![0u8; len[0] as usize];
    stream.read_exact(&mut n)?;
    let mut s = [0u8; 32];
    stream.read_exact(&mut s)?;
    let mut tail = [0u8; 17];
    stream.read_exact(&mut tail)?;
    Ok(ChallengeReply {
        result: head[2],
        big_b: from_le(&b),
        s: from_le(&s),
    })
}

/** @brief Reads a realm list reply into its entries (test client side). */
pub fn read_realm_list(stream: &mut impl Read) -> io::Result<Vec<RealmEntry>> {
    let mut head = [0u8; 3];
    stream.read_exact(&mut head)?;
    let mut body = vec![0u8; u16::from_le_bytes([head[1], head[2]]) as usize];
    stream.read_exact(&mut body)?;
    let mut at = 5;
    let take_str = |at: &mut usize| -> String {
        let end = body[*at..]
            .iter()
            .position(|&c| c == 0)
            .map_or(body.len(), |p| *at + p);
        let s = String::from_utf8_lossy(&body[*at..end]).into_owned();
        *at = end + 1;
        s
    };
    let mut realms = Vec::new();
    for _ in 0..body[4] {
        let icon = u32::from_le_bytes(body[at..at + 4].try_into().expect("4 bytes"));
        let flags = body[at + 4];
        at += 5;
        let name = take_str(&mut at);
        let address = take_str(&mut at);
        let population = f32::from_le_bytes(body[at..at + 4].try_into().expect("4 bytes"));
        realms.push(RealmEntry {
            icon,
            flags,
            name,
            address,
            population,
            characters: body[at + 4],
            timezone: body[at + 5],
        });
        at += 7;
    }
    Ok(realms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief A challenge survives encode and decode, and the derived locale and codes match C++. */
    fn challenge_roundtrip() {
        let c = Challenge {
            build: 7272,
            version: [1, 18, 1],
            platform: *b"68x\0",
            os: *b"niW\0",
            country: *b"BGne",
            login: "DANDYMAN".into(),
        };
        let bytes = c.encode(cmd::LOGON_CHALLENGE);
        let parsed = Challenge::read(&mut &bytes[1..]).expect("parse");
        assert_eq!(parsed, c);
        assert_eq!(parsed.locale_name(), "enGB");
        assert_eq!(fourcc_text(&parsed.os), "niW");
    }

    #[test]
    /** @brief The realm list reply parses back to the same realms. */
    fn realm_list_roundtrip() {
        let realms = vec![RealmEntry {
            icon: 6,
            flags: realm_flag::SPECIFY_BUILD,
            name: "Tortoise RS (1,18,1)".into(),
            address: "127.0.0.1:8091".into(),
            population: 0.5,
            characters: 3,
            timezone: 1,
        }];
        let bytes = realm_list(&realms);
        assert_eq!(
            read_realm_list(&mut bytes.as_slice()).expect("parse"),
            realms
        );
    }
}
