/*!
 * @brief World socket: one thread per connection for the auth handshake and for reading; the world thread
 * writes. Mirrors `WorldSocket`: the challenge, the CMSG_AUTH_SESSION checks, the addon reply and ping
 * answered on the socket itself.
 */

use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tw_auth::bignum::{from_hex, to_le_min};
use tw_auth::random::{OsRandom, RandomSource};
use tw_auth::world::session_digest;
use tw_db::mysql::prelude::Queryable;
use tw_db::mysql::{Pool, params};
use tw_proto::frame::{Framer, Role};
use tw_proto::opcodes as op;
use tw_proto::{Packet, Reader, Writer};
use tw_world::addons::addon_info;

/** @brief `ResponseCodes` used in SMSG_AUTH_RESPONSE. */
pub const AUTH_OK: u8 = 0x0C;
const AUTH_FAILED: u8 = 0x0D;
const AUTH_VERSION_MISMATCH: u8 = 0x14;
const AUTH_UNKNOWN_ACCOUNT: u8 = 0x15;
const AUTH_BANNED: u8 = 0x1C;
/** @brief The only client build the world socket accepts (`IsAcceptableClientBuild`). */
const CLIENT_BUILD: u32 = 5875;
/** @brief A client that sends nothing for this long is dropped (the 1.12 client pings every 30 s). */
const IDLE_TIMEOUT: Duration = Duration::from_secs(120);

/** @brief Sending half of a connection, shared by the socket thread (pong) and the world thread. */
pub type Outlet = Arc<Mutex<Framer<TcpStream>>>;

/** @brief What the socket threads report to the world thread. */
pub enum Event {
    /** @brief A client passed authentication. */
    Connected {
        account: u32,
        connection: u64,
        outlet: Outlet,
    },
    /** @brief A packet for the world, in arrival order per connection. */
    Packet {
        account: u32,
        connection: u64,
        packet: Packet,
    },
    /** @brief The connection closed. */
    Disconnected { account: u32, connection: u64 },
}

/**
 * @brief Accepts connections forever, one thread each. Connections are numbered in accept order, so a stale
 * socket cannot act on a newer session of the same account.
 */
pub fn listen(listener: TcpListener, login: Pool, events: Sender<Event>) {
    for (connection, stream) in (1u64..).zip(listener.incoming()) {
        let Ok(stream) = stream else { continue };
        let (login, events) = (login.clone(), events.clone());
        std::thread::spawn(move || {
            let peer = stream
                .peer_addr()
                .map(|a| a.ip().to_string())
                .unwrap_or_default();
            if let Err(e) = serve(stream, connection, &peer, &login, &events) {
                eprintln!("mangosd-rs: {peer}: {e}");
            }
        });
    }
}

/** @brief Account row read for CMSG_AUTH_SESSION. */
struct AccountRow {
    id: u32,
    session_key: String,
    os: String,
    platform: String,
    banned: bool,
}

/** @brief Raw columns of the account query: id, session key, os, platform, banned. */
type AccountColumns = (
    u32,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<i64>,
);

/** @brief Reads the account as the C++ query does (ban included); `None` when unknown. */
fn load_account(login: &Pool, name: &str) -> Result<Option<AccountRow>, String> {
    let mut c = login.get_conn().map_err(|e| e.to_string())?;
    let row: Option<AccountColumns> = c
        .exec_first(
            "SELECT a.id, a.sessionkey, a.os, a.platform, \
             ab.unbandate > UNIX_TIMESTAMP() OR ab.unbandate = ab.bandate FROM account a \
             LEFT JOIN account_banned ab ON a.id = ab.id AND ab.active = 1 WHERE a.username = :name LIMIT 1",
            params! { "name" => name },
        )
        .map_err(|e| e.to_string())?;
    Ok(row.map(|(id, key, os, platform, banned)| AccountRow {
        id,
        session_key: key.unwrap_or_default(),
        os: os.unwrap_or_default(),
        platform: platform.unwrap_or_default(),
        banned: banned.unwrap_or(0) != 0,
    }))
}

/** @brief Whether the IP is under an active ban (`ip_banned`). */
fn ip_banned(login: &Pool, ip: &str) -> Result<bool, String> {
    let mut c = login.get_conn().map_err(|e| e.to_string())?;
    let n: Option<u32> = c
        .exec_first(
            "SELECT COUNT(*) FROM ip_banned WHERE ip = :ip AND (unbandate > UNIX_TIMESTAMP() OR unbandate = bandate)",
            params! { "ip" => ip },
        )
        .map_err(|e| e.to_string())?;
    Ok(n.unwrap_or(0) > 0)
}

/** @brief Sends a one-byte SMSG_AUTH_RESPONSE refusal and ends the connection. */
fn refuse(framer: &mut Framer<TcpStream>, code: u8, why: &str) -> Result<(), String> {
    let _ = framer.send(&Packet::new(op::SMSG_AUTH_RESPONSE, vec![code]));
    Err(format!("auth refused: {why}"))
}

/** @brief One connection: challenge, auth, then read packets until it closes. */
fn serve(
    stream: TcpStream,
    connection: u64,
    peer: &str,
    login: &Pool,
    events: &Sender<Event>,
) -> Result<(), String> {
    let err = |e: std::io::Error| e.to_string();
    stream.set_nodelay(true).map_err(err)?;
    stream.set_read_timeout(Some(IDLE_TIMEOUT)).map_err(err)?;
    let mut framer = Framer::new(stream.try_clone().map_err(err)?, Role::Server);

    let mut seed = [0u8; 4];
    OsRandom.fill(&mut seed);
    let server_seed = u32::from_le_bytes(seed);
    framer
        .send(&Packet::new(
            op::SMSG_AUTH_CHALLENGE,
            server_seed.to_le_bytes().to_vec(),
        ))
        .map_err(err)?;

    let auth = framer.recv().map_err(err)?;
    if auth.opcode != op::CMSG_AUTH_SESSION {
        return Err(format!(
            "expected CMSG_AUTH_SESSION, got {}",
            op::name(auth.opcode)
        ));
    }
    let mut r = Reader::new(&auth.body);
    let truncated = |_| "truncated CMSG_AUTH_SESSION".to_owned();
    let build = r.u32().map_err(truncated)?;
    r.u32().map_err(truncated)?; // server id
    let account = r.cstring().map_err(truncated)?;
    let client_seed = r.u32().map_err(truncated)?;
    let digest = r.array::<20>().map_err(truncated)?;
    let addons = r.bytes(r.remaining()).map_err(truncated)?;

    if build != CLIENT_BUILD {
        return refuse(
            &mut framer,
            AUTH_VERSION_MISMATCH,
            &format!("build {build}"),
        );
    }
    let Some(row) = load_account(login, &account)? else {
        return refuse(
            &mut framer,
            AUTH_UNKNOWN_ACCOUNT,
            &format!("unknown account {account}"),
        );
    };
    let key = to_le_min(&from_hex(&row.session_key));
    if row.session_key.is_empty() || key.is_empty() {
        return Err(format!("{account} has no session key"));
    }
    if row.banned || ip_banned(login, peer)? {
        return refuse(&mut framer, AUTH_BANNED, &format!("{account} banned"));
    }
    if session_digest(&account, client_seed, server_seed, &key) != digest {
        return refuse(&mut framer, AUTH_FAILED, &format!("{account}: wrong proof"));
    }
    // The client reports its OS and platform reversed ("niW", "68x"); realmd stored them.
    let platform_ok = matches!(
        (row.os.as_str(), row.platform.as_str()),
        ("niW", "68x") | ("XSO", "68x") | ("XSO", "CPP")
    );
    if !platform_ok {
        return Err(format!(
            "{account}: unrecognised OS/platform {}/{}",
            row.os, row.platform
        ));
    }

    framer.start_encryption(&key);
    let mut reader = Framer::new(stream, Role::Server);
    reader.start_encryption(&key);
    let outlet: Outlet = Arc::new(Mutex::new(framer));
    let _ = events.send(Event::Connected {
        account: row.id,
        connection,
        outlet: Arc::clone(&outlet),
    });
    let Some(reply) = addon_info(addons) else {
        let _ = events.send(Event::Disconnected {
            account: row.id,
            connection,
        });
        return Err(format!("{account}: bad addon block"));
    };
    outlet.lock().expect("outlet").send(&reply).map_err(err)?;

    let result = read_loop(&mut reader, &outlet, row.id, connection, events);
    let _ = events.send(Event::Disconnected {
        account: row.id,
        connection,
    });
    result
}

/** @brief Reads packets until the connection closes; pings are answered here, the rest goes to the world. */
fn read_loop(
    reader: &mut Framer<TcpStream>,
    outlet: &Outlet,
    account: u32,
    connection: u64,
    events: &Sender<Event>,
) -> Result<(), String> {
    loop {
        let packet = match reader.recv() {
            Ok(p) => p,
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(e) => return Err(e.to_string()),
        };
        if packet.opcode == op::CMSG_PING {
            let ping = Reader::new(&packet.body).u32().unwrap_or(0);
            let mut pong = Writer::new();
            pong.u32(ping);
            let sent = outlet
                .lock()
                .expect("outlet")
                .send(&Packet::new(op::SMSG_PONG, pong.into_bytes()));
            sent.map_err(|e| e.to_string())?;
            continue;
        }
        if events
            .send(Event::Packet {
                account,
                connection,
                packet,
            })
            .is_err()
        {
            return Ok(());
        }
    }
}
