/*!
 * @brief realmd-rs: login server for the 1.12 client. SRP6 logon, reconnect and the realm list,
 * read from and written to the same `account` and `realmlist` tables as the C++ realmd.
 *
 * Kept from the C++ server: build check, IP and account bans, inactive accounts, IP lock, the
 * session key that mangosd reads. Left out for a solo server: PIN/TOTP grid, geolocking, shop-coin block,
 * e-mail verification, patch download, connection throttling, failed-login bans, proxy headers.
 */

mod realms;
mod session;

use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tw_common::Config;
use tw_db::DbInfo;

use crate::realms::RealmCache;
use crate::session::{Context, KeyCache};

/** @brief Entry point: `realmd-rs [-c realmd.conf]`. */
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = match args.iter().position(|a| a == "-c") {
        Some(i) if i + 1 < args.len() => args[i + 1].clone(),
        _ => "realmd.conf".to_owned(),
    };
    let config = match Config::load(&path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("realmd-rs: cannot read {path}: {e}");
            std::process::exit(1);
        }
    };
    let Some(db) = DbInfo::parse(&config.string("LoginDatabaseInfo", "")) else {
        eprintln!("realmd-rs: LoginDatabaseInfo is missing or malformed in {path}");
        std::process::exit(1);
    };
    let pool = match db.pool(8) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("realmd-rs: cannot connect to {db:?}: {e}");
            std::process::exit(1);
        }
    };

    let realms = Arc::new(RealmCache::new(pool.clone()));
    if let Err(e) = realms.refresh() {
        eprintln!("realmd-rs: cannot read realmlist: {e}");
        std::process::exit(1);
    }
    let refresh_secs = config.value("RealmsStateUpdateDelay", 10u64).max(1);
    {
        let realms = Arc::clone(&realms);
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(refresh_secs));
                if let Err(e) = realms.refresh() {
                    eprintln!("realmd-rs: realm list refresh failed: {e}");
                }
            }
        });
    }

    let bind = format!(
        "{}:{}",
        config.string("BindIP", "0.0.0.0"),
        config.value("RealmServerPort", 3724u16)
    );
    let listener = match TcpListener::bind(&bind) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("realmd-rs: cannot listen on {bind}: {e}");
            std::process::exit(1);
        }
    };
    println!(
        "realmd-rs: listening on {bind}, accounts in {db:?}, {} realm(s)",
        realms.len()
    );

    let context = Arc::new(Context {
        pool,
        realms,
        keys: Mutex::new(KeyCache::default()),
    });
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let context = Arc::clone(&context);
        std::thread::spawn(move || {
            let peer = stream
                .peer_addr()
                .map(|a| a.ip().to_string())
                .unwrap_or_default();
            if let Err(e) = session::run(stream, &peer, &context)
                && e.kind() != std::io::ErrorKind::UnexpectedEof
            {
                eprintln!("realmd-rs: {peer}: {e}");
            }
        });
    }
}
