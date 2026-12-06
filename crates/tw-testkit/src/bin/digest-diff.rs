/*!
 * @brief Compares two replay traces and prints the first tick where they differ.
 * Exit codes: 0 identical, 1 different, 2 usage or input error.
 */

use std::fs::File;
use std::io::BufReader;
use std::process::ExitCode;

use tw_testkit::{Difference, Outcome, compare};

/** @brief Entity differences printed before the rest is summarised. */
const MAX_LISTED: usize = 25;

/** @brief Opens a trace file for buffered reading. */
fn open(path: &str) -> Result<BufReader<File>, String> {
    File::open(path)
        .map(BufReader::new)
        .map_err(|e| format!("{path}: {e}"))
}

/** @brief Entry point: `digest-diff <trace-a> <trace-b>`. */
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: digest-diff <trace-a> <trace-b>");
        return ExitCode::from(2);
    }
    let (a, b) = match (open(&args[1]), open(&args[2])) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    match compare(a, b) {
        Err((side, e)) => {
            eprintln!("trace {side}: {e}");
            ExitCode::from(2)
        }
        Ok(Outcome::Identical { ticks }) => {
            println!("identical: {ticks} ticks");
            ExitCode::SUCCESS
        }
        Ok(Outcome::TickMismatch { tick_a, tick_b }) => {
            let show =
                |t: Option<u64>| t.map_or("end of trace".to_owned(), |t| format!("tick {t}"));
            println!(
                "tick sequence differs: A has {}, B has {}",
                show(tick_a),
                show(tick_b)
            );
            ExitCode::from(1)
        }
        Ok(Outcome::Diverged { tick, differences }) => {
            println!(
                "first divergence at tick {tick}: {} differences",
                differences.len()
            );
            for d in differences.iter().take(MAX_LISTED) {
                match d {
                    Difference::OnlyInA(r) => println!("  only in A: {r}"),
                    Difference::OnlyInB(r) => println!("  only in B: {r}"),
                    Difference::Changed { a, b } => println!("  A: {a}\n  B: {b}"),
                }
            }
            if differences.len() > MAX_LISTED {
                println!("  ... {} more", differences.len() - MAX_LISTED);
            }
            ExitCode::from(1)
        }
    }
}
