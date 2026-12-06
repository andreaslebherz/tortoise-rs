/*!
 * @brief One client connection: logon challenge and proof, reconnect, realm list (`AuthSocket.cpp`).
 */

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};

use num_bigint::BigUint;
use tw_auth::bignum::{from_hex, to_hex};
use tw_auth::packets::{self, Challenge, LogonProof, ReconnectProof, cmd, result};
use tw_auth::random::{OsRandom, random_number};
use tw_auth::srp6::{Group, ServerChallenge, reconnect_valid, verifier};
use tw_db::mysql::prelude::Queryable;
use tw_db::mysql::{Pool, params};

use crate::realms::{MIN_BUILD, RealmCache};

/** @brief Account lock flag: only the last IP may log in. */
const IP_LOCK: u32 = 1;

/** @brief Session keys of recent logins, for reconnects (the C++ `keyCache`). */
#[derive(Default)]
pub struct KeyCache {
    keys: HashMap<String, (BigUint, u32)>,
}

/** @brief State shared by all connections. */
pub struct Context {
    pub pool: Pool,
    pub realms: Arc<RealmCache>,
    pub keys: Mutex<KeyCache>,
}

/** @brief Columns read at logon: pass hash, id, lock flags, last IP, v, s, rank, active. */
type AccountRow = (
    String,
    u32,
    u32,
    String,
    Option<String>,
    Option<String>,
    u8,
    u8,
);

/** @brief Account fields the logon needs. */
struct Account {
    id: u32,
    security: u8,
}

/** @brief Where the conversation with the client stands. */
enum State {
    Challenge,
    Proof {
        challenge: Challenge,
        account: Account,
        server: ServerChallenge,
    },
    ReconnectProof {
        login: String,
        build: u16,
        key: BigUint,
        account: u32,
        server_challenge: BigUint,
    },
    Authed {
        account: u32,
        security: u8,
        build: u16,
    },
}

/** @brief Wraps a database error as an I/O error so the connection ends cleanly. */
fn db(e: tw_db::mysql::Error) -> io::Error {
    io::Error::other(e)
}

/** @brief Serves one connection until the client leaves or misbehaves. */
pub fn run(mut stream: TcpStream, peer: &str, ctx: &Context) -> io::Result<()> {
    let group = Group::default();
    let mut state = State::Challenge;
    loop {
        let mut command = [0u8; 1];
        stream.read_exact(&mut command)?;
        state = match (command[0], state) {
            (cmd::LOGON_CHALLENGE, State::Challenge) => {
                let challenge = Challenge::read(&mut stream)?;
                match logon_challenge(&group, challenge, peer, ctx)? {
                    (reply, Some(next)) => {
                        stream.write_all(&reply)?;
                        next
                    }
                    (reply, None) => {
                        stream.write_all(&reply)?;
                        return Ok(());
                    }
                }
            }
            (
                cmd::LOGON_PROOF,
                State::Proof {
                    challenge,
                    account,
                    server,
                },
            ) => {
                let proof = LogonProof::read(&mut stream)?;
                if challenge.build < MIN_BUILD {
                    stream.write_all(&packets::challenge_fail(result::FAIL_VERSION_INVALID))?;
                    return Ok(());
                }
                let Some(outcome) = server.verify(&group, &challenge.login, &proof.a, &proof.m1)
                else {
                    return Ok(());
                };
                if !outcome.accepted {
                    // The 1.12 client refuses further attempts after FAIL_INCORRECT_PASSWORD, so C++ sends this.
                    stream.write_all(&packets::proof_fail(result::FAIL_UNKNOWN_ACCOUNT))?;
                    println!("realmd-rs: {peer}: wrong password for {}", challenge.login);
                    return Ok(());
                }
                store_session(&ctx.pool, &challenge, peer, &outcome.key).map_err(db)?;
                ctx.keys
                    .lock()
                    .expect("lock")
                    .keys
                    .insert(challenge.login.clone(), (outcome.key, account.id));
                stream.write_all(&packets::proof_ok(&outcome.m2))?;
                println!("realmd-rs: {peer}: {} logged in", challenge.login);
                State::Authed {
                    account: account.id,
                    security: account.security,
                    build: challenge.build,
                }
            }
            (cmd::RECONNECT_CHALLENGE, State::Challenge) => {
                let challenge = Challenge::read(&mut stream)?;
                let Some((key, account)) = find_session(ctx, &challenge.login).map_err(db)? else {
                    println!(
                        "realmd-rs: {peer}: no session to resume for {}",
                        challenge.login
                    );
                    return Ok(());
                };
                let server_challenge = random_number(&mut OsRandom, 16);
                stream.write_all(&packets::reconnect_challenge(&server_challenge))?;
                State::ReconnectProof {
                    login: challenge.login,
                    build: challenge.build,
                    key,
                    account,
                    server_challenge,
                }
            }
            (
                cmd::RECONNECT_PROOF,
                State::ReconnectProof {
                    login,
                    build,
                    key,
                    account,
                    server_challenge,
                },
            ) => {
                let proof = ReconnectProof::read(&mut stream)?;
                if !reconnect_valid(&login, &proof.r1, &server_challenge, &key, &proof.r2) {
                    println!("realmd-rs: {peer}: invalid reconnect for {login}");
                    return Ok(());
                }
                stream.write_all(&packets::reconnect_result(result::SUCCESS))?;
                let security = account_security(&ctx.pool, account).map_err(db)?;
                State::Authed {
                    account,
                    security,
                    build,
                }
            }
            (
                cmd::REALM_LIST,
                State::Authed {
                    account,
                    security,
                    build,
                },
            ) => {
                let mut rest = [0u8; 4];
                stream.read_exact(&mut rest)?;
                let entries = ctx
                    .realms
                    .entries_for(account, security, build)
                    .map_err(db)?;
                stream.write_all(&packets::realm_list(&entries))?;
                State::Authed {
                    account,
                    security,
                    build,
                }
            }
            _ => return Ok(()),
        };
    }
}

/** @brief Checks bans and the account, prepares SRP6 and returns the reply and the next state (`None` ends). */
fn logon_challenge(
    group: &Group,
    challenge: Challenge,
    peer: &str,
    ctx: &Context,
) -> io::Result<(Vec<u8>, Option<State>)> {
    let mut conn = ctx.pool.get_conn().map_err(db)?;
    let ip_banned: Option<u64> = conn
        .exec_first(
            "SELECT unbandate FROM ip_banned WHERE (unbandate = bandate OR unbandate > UNIX_TIMESTAMP()) AND ip = :ip",
            params! { "ip" => peer },
        )
        .map_err(db)?;
    if ip_banned.is_some() {
        return Ok((packets::challenge_fail(result::FAIL_DB_BUSY), None));
    }
    let row: Option<AccountRow> = conn
        .exec_first(
            "SELECT sha_pass_hash, id, locked, last_ip, v, s, `rank`, active FROM account WHERE username = :name",
            params! { "name" => &challenge.login },
        )
        .map_err(db)?;
    let Some((pass_hash, id, locked, last_ip, db_v, db_s, security, active)) = row else {
        return Ok((packets::challenge_fail(result::FAIL_UNKNOWN_ACCOUNT), None));
    };
    if active == 0 {
        return Ok((
            packets::challenge_fail(result::FAIL_INCORRECT_PASSWORD),
            None,
        ));
    }
    if locked & IP_LOCK != 0 && last_ip != peer {
        return Ok((packets::challenge_fail(result::FAIL_SUSPENDED), None));
    }
    let ban: Option<(u64, u64)> = conn
        .exec_first(
            "SELECT bandate, unbandate FROM account_banned WHERE id = :id AND active = 1 \
             AND (unbandate > UNIX_TIMESTAMP() OR unbandate = bandate) LIMIT 1",
            params! { "id" => id },
        )
        .map_err(db)?;
    if let Some((bandate, unbandate)) = ban {
        let code = if bandate == unbandate {
            result::FAIL_BANNED
        } else {
            result::FAIL_SUSPENDED
        };
        return Ok((packets::challenge_fail(code), None));
    }

    // Stored values are reused only when both are full 32-byte hex, as in C++; otherwise a new salt is made.
    let (s, v) = match (db_s, db_v) {
        (Some(s), Some(v)) if s.len() == 64 && v.len() == 64 => (from_hex(&s), from_hex(&v)),
        _ => {
            let s = random_number(&mut OsRandom, 32);
            let v = verifier(group, &pass_hash, &s);
            conn.exec_drop(
                "UPDATE account SET v = :v, s = :s WHERE username = :name",
                params! { "v" => to_hex(&v), "s" => to_hex(&s), "name" => &challenge.login },
            )
            .map_err(db)?;
            (s, v)
        }
    };
    let server = ServerChallenge::new(group, s.clone(), v, &mut OsRandom);
    let reply = packets::challenge_ok(&server.big_b, &group.g, &group.n, &s);
    let account = Account { id, security };
    Ok((
        reply,
        Some(State::Proof {
            challenge,
            account,
            server,
        }),
    ))
}

/** @brief Writes the session key and login details that mangosd reads when the client connects. */
fn store_session(
    pool: &Pool,
    challenge: &Challenge,
    peer: &str,
    key: &BigUint,
) -> Result<(), tw_db::mysql::Error> {
    let locale = match challenge.locale_name().as_str() {
        "koKR" => 1,
        "frFR" => 2,
        "deDE" => 3,
        "zhCN" => 4,
        "zhTW" => 5,
        "esES" => 6,
        "esMX" => 7,
        "ruRU" => 8,
        _ => 0,
    };
    pool.get_conn()?.exec_drop(
        "UPDATE account SET sessionkey = :key, last_ip = :ip, last_login = NOW(), locale = :locale, \
         failed_logins = 0, os = :os, platform = :platform WHERE username = :name",
        params! {
            "key" => to_hex(key),
            "ip" => peer,
            "locale" => locale,
            "os" => packets::fourcc_text(&challenge.os),
            "platform" => packets::fourcc_text(&challenge.platform),
            "name" => &challenge.login,
        },
    )
}

/** @brief Session to resume: the in-memory cache first, then the stored key (survives a realmd restart). */
fn find_session(ctx: &Context, login: &str) -> Result<Option<(BigUint, u32)>, tw_db::mysql::Error> {
    if let Some(found) = ctx.keys.lock().expect("lock").keys.get(login) {
        return Ok(Some(found.clone()));
    }
    let row: Option<(Option<String>, u32)> = ctx.pool.get_conn()?.exec_first(
        "SELECT sessionkey, id FROM account WHERE username = :name",
        params! { "name" => login },
    )?;
    Ok(row.and_then(|(key, id)| key.filter(|k| !k.is_empty()).map(|k| (from_hex(&k), id))))
}

/** @brief Account security level (`rank`), used to hide realms above it. */
fn account_security(pool: &Pool, account: u32) -> Result<u8, tw_db::mysql::Error> {
    let rank: Option<u8> = pool.get_conn()?.exec_first(
        "SELECT `rank` FROM account WHERE id = :id",
        params! { "id" => account },
    )?;
    Ok(rank.unwrap_or(0))
}
