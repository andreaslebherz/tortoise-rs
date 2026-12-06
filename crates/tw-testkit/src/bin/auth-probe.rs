/*!
 * @brief Headless login as the 1.12 client does it: challenge, proof, realm list, then a reconnect.
 * `auth-probe <host:port> <user> <password>`; exit 0 when every step succeeded.
 */

use std::process::ExitCode;

use tw_testkit::auth_client::{login, reconnect};

/** @brief Entry point. */
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 4 {
        eprintln!("usage: auth-probe <host:port> <user> <password>");
        return ExitCode::from(2);
    }
    let session = match login(&args[1], &args[2], &args[3]) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("auth-probe: {e}");
            return ExitCode::from(1);
        }
    };
    println!(
        "login ok, session key {} bytes",
        session.key.to_bytes_le().len()
    );
    for realm in &session.realms {
        println!(
            "realm {:?} at {} flags {:#04x} icon {} characters {} timezone {}",
            realm.name, realm.address, realm.flags, realm.icon, realm.characters, realm.timezone
        );
    }
    match reconnect(&args[1], &session) {
        Ok(()) => {
            println!("reconnect ok");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("auth-probe: {e}");
            ExitCode::from(1)
        }
    }
}
