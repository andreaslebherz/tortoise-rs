/*!
 * @brief Headless login against a realmd (C++ or Rust), as the Turtle WoW 1.18.1 Windows client does it.
 */

use std::io::{Read, Write};
use std::net::TcpStream;

use num_bigint::BigUint;
use tw_auth::packets::{self, Challenge, LogonProof, RealmEntry, ReconnectProof, cmd, result};
use tw_auth::random::OsRandom;
use tw_auth::srp6::{Group, client_proof, reconnect_hash};

/** @brief Result of a successful login. */
pub struct Login {
    pub login: String,
    pub key: BigUint,
    pub realms: Vec<RealmEntry>,
}

/** @brief The challenge the 1.18.1 client sends. */
pub fn client_challenge(login: &str) -> Challenge {
    Challenge {
        build: 7272,
        version: [1, 18, 1],
        platform: *b"68x\0",
        os: *b"niW\0",
        country: *b"BGne",
        login: login.to_uppercase(),
    }
}

/** @brief Logs in and fetches the realm list; errors describe the step that failed. */
pub fn login(addr: &str, user: &str, password: &str) -> Result<Login, String> {
    let group = Group::default();
    let login = user.to_uppercase();
    let io = |e: std::io::Error| e.to_string();
    let mut stream = TcpStream::connect(addr).map_err(io)?;
    stream
        .write_all(&client_challenge(&login).encode(cmd::LOGON_CHALLENGE))
        .map_err(io)?;
    let reply = packets::read_challenge_reply(&mut stream).map_err(io)?;
    if reply.result != result::SUCCESS {
        return Err(format!("challenge refused, code {:#04x}", reply.result));
    }
    let proof = client_proof(
        &group,
        &login,
        password,
        &reply.big_b,
        &reply.s,
        &mut OsRandom,
    );
    let sent = LogonProof {
        a: proof.a,
        m1: proof.m1,
        crc: [0; 20],
        security_flags: 0,
    };
    stream.write_all(&sent.encode()).map_err(io)?;
    let mut head = [0u8; 2];
    stream.read_exact(&mut head).map_err(io)?;
    if head[1] != result::SUCCESS {
        return Err(format!("proof refused, code {:#04x}", head[1]));
    }
    let mut rest = [0u8; 24];
    stream.read_exact(&mut rest).map_err(io)?;
    if rest[..20] != proof.expected_m2 {
        return Err("server M2 does not match: the server does not know the password".into());
    }
    stream
        .write_all(&[cmd::REALM_LIST, 0, 0, 0, 0])
        .map_err(io)?;
    let realms = packets::read_realm_list(&mut stream).map_err(io)?;
    Ok(Login {
        login,
        key: proof.key,
        realms,
    })
}

/** @brief Resumes a session with the reconnect handshake. */
pub fn reconnect(addr: &str, session: &Login) -> Result<(), String> {
    let io = |e: std::io::Error| e.to_string();
    let mut stream = TcpStream::connect(addr).map_err(io)?;
    stream
        .write_all(&client_challenge(&session.login).encode(cmd::RECONNECT_CHALLENGE))
        .map_err(io)?;
    let mut buf = [0u8; 34];
    stream.read_exact(&mut buf).map_err(io)?;
    let server_challenge = tw_auth::bignum::from_le(&buf[2..18]);
    let r1 = [7u8; 16];
    let r2 = reconnect_hash(&session.login, &r1, &server_challenge, &session.key);
    stream
        .write_all(
            &ReconnectProof {
                r1,
                r2,
                r3: [0; 20],
            }
            .encode(),
        )
        .map_err(io)?;
    let mut head = [0u8; 2];
    stream.read_exact(&mut head).map_err(io)?;
    if head[1] != result::SUCCESS {
        return Err(format!("reconnect refused, code {:#04x}", head[1]));
    }
    Ok(())
}
