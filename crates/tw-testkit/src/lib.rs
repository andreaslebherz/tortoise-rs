/*!
 * @brief Test kit for the port: replay traces and their comparison, plus headless clients that log in
 * and play the way the 1.12 client does, against either the C++ or the Rust servers.
 */

pub mod auth_client;
pub mod digest;
pub mod trace;
pub mod world_client;

pub use trace::{
    Difference, Kind, Outcome, ParseError, Record, TickGroup, TraceReader, compare, diff_groups,
    parse_line,
};
