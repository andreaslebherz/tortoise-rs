/*!
 * @brief Headless world session: auth handshake, character list and creation, entering the world.
 */

use std::collections::BTreeMap;
use std::net::TcpStream;
use std::time::{Duration, Instant};

use num_bigint::BigUint;
use tw_auth::bignum::to_le_min;
use tw_auth::world::session_digest;
use tw_proto::frame::{Framer, Role};
use tw_proto::opcodes::{self as op, name};
use tw_proto::{Packet, Reader, Writer};

/** @brief `AUTH_OK` in SMSG_AUTH_RESPONSE. */
const AUTH_OK: u8 = 0x0C;
/** @brief `CHAR_CREATE_SUCCESS` in SMSG_CHAR_CREATE (1.12). */
pub const CHAR_CREATE_SUCCESS: u8 = 0x2E;

/** @brief A character from SMSG_CHAR_ENUM. */
#[derive(Debug, Clone)]
pub struct Character {
    pub guid: u64,
    pub name: String,
    pub race: u8,
    pub class: u8,
    pub level: u8,
    pub zone: u32,
    pub map: u32,
    pub pos: [f32; 3],
}

/** @brief An authenticated world connection. */
pub struct WorldSession {
    framer: Framer<TcpStream>,
    capture: Option<(std::fs::File, Instant)>,
}

/** @brief Wraps protocol errors as strings for test output. */
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/** @brief Addon block of a fresh client: the four fingerprint addons, flags 1, zlib with size prefix. */
fn addon_block() -> Vec<u8> {
    let mut plain = Writer::new();
    for addon in [
        "Blizzard_BindingUI",
        "Blizzard_InspectUI",
        "Blizzard_MacroUI",
        "Blizzard_RaidUI",
    ] {
        plain.cstring(addon).u8(1).u32(0x4C1C_776D).u32(0);
    }
    let plain = plain.into_bytes();
    let mut out = Writer::new();
    out.u32(plain.len() as u32)
        .bytes(&miniz_oxide::deflate::compress_to_vec_zlib(&plain, 6));
    out.into_bytes()
}

impl WorldSession {
    /** @brief Connects, answers the auth challenge with the session key from realmd, waits for AUTH_OK. */
    pub fn connect(addr: &str, account: &str, key: &BigUint) -> Result<Self, String> {
        let stream = TcpStream::connect(addr).map_err(err)?;
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .map_err(err)?;
        let mut framer = Framer::new(stream, Role::Client);
        let challenge = framer.recv().map_err(err)?;
        if challenge.opcode != op::SMSG_AUTH_CHALLENGE {
            return Err(format!(
                "expected SMSG_AUTH_CHALLENGE, got {}",
                name(challenge.opcode)
            ));
        }
        let server_seed = Reader::new(&challenge.body).u32().map_err(err)?;
        let client_seed = 0x1234_5678u32;
        let key_bytes = to_le_min(key);
        let digest = session_digest(account, client_seed, server_seed, &key_bytes);
        let mut body = Writer::new();
        // Turtle WoW clients send 7272 to realmd but the original 1.12.1 build 5875 to the world server.
        body.u32(5875)
            .u32(0)
            .cstring(account)
            .u32(client_seed)
            .bytes(&digest)
            .bytes(&addon_block());
        framer
            .send(&Packet::new(op::CMSG_AUTH_SESSION, body.into_bytes()))
            .map_err(err)?;
        framer.start_encryption(&key_bytes);
        let mut session = Self {
            framer,
            capture: None,
        };
        let response = session.wait_for(op::SMSG_AUTH_RESPONSE, Duration::from_secs(30))?;
        match response.body.first() {
            Some(&AUTH_OK) => Ok(session),
            other => Err(format!("auth refused, code {other:?}")),
        }
    }

    /** @brief Sends one packet. */
    pub fn send(&mut self, opcode: u16, body: Vec<u8>) -> Result<(), String> {
        self.framer.send(&Packet::new(opcode, body)).map_err(err)
    }

    /** @brief Next packet from the server (also written to the capture file, if any). */
    pub fn recv(&mut self) -> Result<Packet, String> {
        let packet = self.framer.recv().map_err(err)?;
        if let Some((file, start)) = &mut self.capture {
            use std::io::Write;
            let hex: String = packet.body.iter().map(|b| format!("{b:02x}")).collect();
            let _ = writeln!(
                file,
                "{} {:04x} {hex}",
                start.elapsed().as_millis(),
                packet.opcode
            );
        }
        Ok(packet)
    }

    /** @brief Reads until a packet with the opcode arrives; other packets are dropped. */
    pub fn wait_for(&mut self, opcode: u16, timeout: Duration) -> Result<Packet, String> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            let packet = self.recv()?;
            if packet.opcode == opcode {
                return Ok(packet);
            }
        }
        Err(format!("no {} within {timeout:?}", name(opcode)))
    }

    /** @brief Character list of the account. */
    pub fn characters(&mut self) -> Result<Vec<Character>, String> {
        self.send(op::CMSG_CHAR_ENUM, Vec::new())?;
        let packet = self.wait_for(op::SMSG_CHAR_ENUM, Duration::from_secs(30))?;
        let mut r = Reader::new(&packet.body);
        let count = r.u8().map_err(err)?;
        let mut out = Vec::new();
        for _ in 0..count {
            let guid = r.u64().map_err(err)?;
            let name = r.cstring().map_err(err)?;
            let race = r.u8().map_err(err)?;
            let class = r.u8().map_err(err)?;
            r.bytes(6).map_err(err)?; // gender, skin, face, hair style, hair colour, facial hair
            let level = r.u8().map_err(err)?;
            let zone = r.u32().map_err(err)?;
            let map = r.u32().map_err(err)?;
            let pos = [
                r.f32().map_err(err)?,
                r.f32().map_err(err)?,
                r.f32().map_err(err)?,
            ];
            r.bytes(4 + 4 + 1 + 12 + 20 * 5).map_err(err)?; // guild, flags, first login, pet, equipment
            out.push(Character {
                guid,
                name,
                race,
                class,
                level,
                zone,
                map,
                pos,
            });
        }
        Ok(out)
    }

    /** @brief Creates a character; returns the SMSG_CHAR_CREATE result code. */
    pub fn create_character(&mut self, name: &str, race: u8, class: u8) -> Result<u8, String> {
        let mut body = Writer::new();
        // gender, skin, face, hair style, hair colour, facial hair, outfit; then Turtle's challenge mask
        body.cstring(name).u8(race).u8(class).bytes(&[0; 7]).u32(0);
        self.send(op::CMSG_CHAR_CREATE, body.into_bytes())?;
        let packet = self.wait_for(op::SMSG_CHAR_CREATE, Duration::from_secs(30))?;
        packet
            .body
            .first()
            .copied()
            .ok_or_else(|| "empty SMSG_CHAR_CREATE".to_owned())
    }

    /** @brief Enters the world with a character and waits for SMSG_LOGIN_VERIFY_WORLD. */
    pub fn enter_world(&mut self, guid: u64) -> Result<(), String> {
        let mut body = Writer::new();
        body.u64(guid);
        self.send(op::CMSG_PLAYER_LOGIN, body.into_bytes())?;
        self.wait_for(op::SMSG_LOGIN_VERIFY_WORLD, Duration::from_secs(60))
            .map(|_| ())
    }

    /** @brief Writes every packet received from now on to a file: "<ms> <opcode hex> <body hex>" per line. */
    pub fn capture_to(&mut self, path: &std::path::Path) -> Result<(), String> {
        self.capture = Some((std::fs::File::create(path).map_err(err)?, Instant::now()));
        Ok(())
    }

    /** @brief Collects every packet for a while. */
    pub fn collect(&mut self, duration: Duration) -> Vec<Packet> {
        let deadline = Instant::now() + duration;
        let mut out = Vec::new();
        let _ = self.framer.get_ref().set_read_timeout(Some(Duration::from_millis(200)));
        while Instant::now() < deadline {
            match self.recv() {
                Ok(packet) => out.push(packet),
                Err(e) if e.contains("timed out") || e.contains("would block") || e.contains("temporarily") => {}
                Err(_) => break,
            }
        }
        out
    }

    /** @brief Collects every packet for a while and counts them by opcode name. */
    pub fn listen(&mut self, duration: Duration) -> BTreeMap<&'static str, u32> {
        let deadline = Instant::now() + duration;
        let mut histogram = BTreeMap::new();
        let _ = self
            .framer
            .get_ref()
            .set_read_timeout(Some(Duration::from_millis(500)));
        while Instant::now() < deadline {
            match self.recv() {
                Ok(packet) => *histogram.entry(name(packet.opcode)).or_insert(0) += 1,
                Err(e)
                    if e.contains("timed out")
                        || e.contains("would block")
                        || e.contains("temporarily") => {}
                Err(_) => break,
            }
        }
        histogram
    }
}
