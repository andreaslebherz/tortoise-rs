/*!
 * @brief Builds `SMSG_CHAR_ENUM` for an account from the twrs_* databases and compares it byte for byte with
 * the one captured from the C++ server by `world-probe ... <capture file>`.
 * `enum-check <account id> <capture file>`; exit 0 when identical.
 */

use std::path::PathBuf;
use std::process::ExitCode;

use tw_db::DbInfo;
use tw_world::char_enum::{WorldEnumData, build, load_rows};

/** @brief Entry point. */
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let account: u32 = args
        .get(1)
        .and_then(|a| a.parse().ok())
        .expect("account id");
    let capture = std::fs::read_to_string(&args[2]).expect("capture file");
    let cnf =
        PathBuf::from(std::env::var("HOME").expect("HOME")).join(".config/tortoise-rs/my.cnf");
    let world = DbInfo::from_mycnf(&cnf, "twrs_world")
        .expect("credentials")
        .pool(2)
        .expect("world db");
    let chars = DbInfo::from_mycnf(&cnf, "twrs_char")
        .expect("credentials")
        .pool(2)
        .expect("char db");
    let data = WorldEnumData::load(&world).expect("static data");
    let ours = build(&load_rows(&chars, account).expect("rows"), &data);
    let theirs = capture
        .lines()
        .filter_map(|l| l.split_once(' ').map(|(_, rest)| rest))
        .filter_map(|rest| {
            rest.strip_prefix("003b ")
                .or_else(|| (rest == "003b").then_some(""))
        })
        // The last list reflects the characters as they are now (the probe may have created one).
        .next_back()
        .expect("no SMSG_CHAR_ENUM in capture");
    let ours_hex: String = ours.body.iter().map(|b| format!("{b:02x}")).collect();
    if ours_hex == theirs {
        println!(
            "identical: {} characters, {} bytes",
            ours.body[0],
            ours.body.len()
        );
        return ExitCode::SUCCESS;
    }
    let first = ours_hex
        .as_bytes()
        .iter()
        .zip(theirs.as_bytes())
        .position(|(a, b)| a != b)
        .unwrap_or(0)
        / 2;
    println!(
        "differ at byte {first}: ours {} bytes, C++ {} bytes",
        ours.body.len(),
        theirs.len() / 2
    );
    println!(
        "ours  {}",
        &ours_hex[first.saturating_sub(8) * 2..(first * 2 + 40).min(ours_hex.len())]
    );
    println!(
        "C++   {}",
        &theirs[first.saturating_sub(8) * 2..(first * 2 + 40).min(theirs.len())]
    );
    ExitCode::from(1)
}
