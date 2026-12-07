/*!
 * @brief Builds the database-driven login packets of a character and compares each with the first packet of
 * the same opcode in a C++ capture (`world-probe ... <capture file>` entering the world with it).
 * `login-check <account id> <character guid> <capture file> [motd]`; exit 0 when all are identical.
 */

use std::path::PathBuf;
use std::process::ExitCode;

use tw_db::DbInfo;
use tw_proto::opcodes::name;
use tw_world::login;

/** @brief Entry point. */
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let account: u32 = args
        .get(1)
        .and_then(|a| a.parse().ok())
        .expect("account id");
    let guid: u32 = args
        .get(2)
        .and_then(|a| a.parse().ok())
        .expect("character guid");
    let capture =
        std::fs::read_to_string(args.get(3).expect("capture file")).expect("capture file");
    let motd = args.get(4).cloned().unwrap_or_default();
    let cnf =
        PathBuf::from(std::env::var("HOME").expect("HOME")).join(".config/tortoise-rs/my.cnf");
    let chars = DbInfo::from_mycnf(&cnf, "twrs_char")
        .expect("credentials")
        .pool(2)
        .expect("char db");
    let world = DbInfo::from_mycnf(&cnf, "twrs_world")
        .expect("credentials")
        .pool(2)
        .expect("world db");
    let player = tw_world::player::load_row(&chars, guid)
        .expect("query")
        .expect("no such character");
    let factions = tw_world::reputation::Factions::load(&world).expect("factions");
    let reputations = factions.initial_list(
        player.race,
        player.class,
        &tw_world::reputation::load_stored(&chars, guid).expect("reputations"),
    );
    let row = login::load_login_row(&chars, guid)
        .expect("query")
        .expect("no such character");
    let mut ours = vec![
        login::verify_world(&row),
        login::account_data_times(),
        login::rest_start(),
        login::bind_point(&row),
        login::tutorial_flags(&login::load_tutorials(&chars, account).expect("tutorials")),
        login::action_buttons(&login::load_actions(&chars, guid).expect("actions")),
        tw_world::reputation::initialize_factions(&reputations),
    ];
    ours.extend(login::motd(&motd).into_iter().take(1));

    let mut failed = false;
    for packet in &ours {
        let opcode = format!("{:04x}", packet.opcode);
        let theirs = capture.lines().find_map(|l| {
            let mut parts = l.split(' ');
            parts.next();
            (parts.next() == Some(opcode.as_str())).then(|| parts.next().unwrap_or("").to_owned())
        });
        let hex: String = packet.body.iter().map(|b| format!("{b:02x}")).collect();
        let verdict = match &theirs {
            None => "not in capture".to_owned(),
            Some(t) if *t == hex => "identical".to_owned(),
            Some(t) => {
                failed = true;
                format!("DIFFERS\n    ours {hex}\n    C++  {t}")
            }
        };
        println!(
            "{:28} {:4} B  {verdict}",
            name(packet.opcode),
            packet.body.len()
        );
    }
    if failed {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}
