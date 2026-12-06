/*!
 * @brief Database access for the tortoise-rs servers: MaNGOS connection strings and a MySQL/MariaDB pool.
 *
 * Statements use bound parameters, so nothing needs escaping by hand (the C++ code escapes strings itself).
 */

use std::fmt;

pub use mysql;
use mysql::{OptsBuilder, Pool, PoolConstraints, PoolOpts};

/** @brief A MaNGOS connection string: `host;port;user;password;database`. */
#[derive(Clone, PartialEq, Eq)]
pub struct DbInfo {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
    pub database: String,
}

impl fmt::Debug for DbInfo {
    /** @brief Prints everything except the password. */
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}@{}:{}/{}",
            self.user, self.host, self.port, self.database
        )
    }
}

impl DbInfo {
    /** @brief Parses `host;port;user;password;database`; `None` when a field is missing or the port is bad. */
    pub fn parse(text: &str) -> Option<Self> {
        let parts: Vec<&str> = text.split(';').collect();
        if parts.len() != 5 {
            return None;
        }
        Some(Self {
            host: parts[0].to_owned(),
            port: parts[1].parse().ok()?,
            user: parts[2].to_owned(),
            password: parts[3].to_owned(),
            database: parts[4].to_owned(),
        })
    }

    /** @brief Opens a connection pool of up to `connections` connections. */
    pub fn pool(&self, connections: usize) -> Result<Pool, mysql::Error> {
        let constraints = PoolConstraints::new(1, connections.max(1)).expect("min <= max");
        let opts = OptsBuilder::new()
            .ip_or_hostname(Some(self.host.clone()))
            .tcp_port(self.port)
            .user(Some(self.user.clone()))
            .pass(Some(self.password.clone()))
            .db_name(Some(self.database.clone()))
            .pool_opts(PoolOpts::default().with_constraints(constraints));
        Pool::new(opts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief Connection strings parse, and the password never shows in debug output. */
    fn parses_and_hides_password() {
        let info = DbInfo::parse("127.0.0.1;3306;user;secret;tw_logon").expect("valid");
        assert_eq!(info.port, 3306);
        assert_eq!(info.database, "tw_logon");
        assert!(!format!("{info:?}").contains("secret"));
        assert!(DbInfo::parse("127.0.0.1;x;u;p;d").is_none());
        assert!(DbInfo::parse("a;b").is_none());
    }
}
