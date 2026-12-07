/*!
 * @brief Shared basics for the tortoise-rs servers: configuration files in the MaNGOS `.conf` format.
 */

pub mod config;
pub mod rng;
pub mod stdorder;

pub use config::Config;
