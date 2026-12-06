/*!
 * @brief Reader for MaNGOS-style configuration files: `Key = Value` lines, `#` comments, optional quotes.
 *
 * The existing `mangosd.conf` and `realmd.conf` files are read unchanged, so both servers can share them.
 */

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::str::FromStr;

/** @brief Parsed configuration; when a key appears twice, the last value wins. */
#[derive(Debug, Default, Clone)]
pub struct Config {
    values: HashMap<String, String>,
}

impl Config {
    /** @brief Reads and parses a configuration file. */
    pub fn load(path: impl AsRef<Path>) -> io::Result<Self> {
        Ok(Self::parse(&std::fs::read_to_string(path)?))
    }

    /** @brief Parses configuration text. Lines without `=` (section headers, junk) are ignored. */
    pub fn parse(text: &str) -> Self {
        let mut values = HashMap::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with('[') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            let value = value
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .unwrap_or(value);
            values.insert(key.trim().to_owned(), value.to_owned());
        }
        Self { values }
    }

    /** @brief Raw value of a key, if present. */
    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    /** @brief String value, or the default when the key is missing. */
    pub fn string(&self, key: &str, default: &str) -> String {
        self.get(key).unwrap_or(default).to_owned()
    }

    /** @brief Parsed value, or the default when the key is missing or does not parse. */
    pub fn value<T: FromStr>(&self, key: &str, default: T) -> T {
        self.get(key)
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    }

    /** @brief Boolean value: `1`, `true`, `yes` are true (as in MaNGOS), anything else false. */
    pub fn flag(&self, key: &str, default: bool) -> bool {
        match self.get(key) {
            Some(v) => matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"),
            None => default,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief Quotes, comments, spacing and duplicate keys behave as in the C++ reader. */
    fn parses_mangos_format() {
        let cfg = Config::parse(
            "# comment\n[RealmdConf]\nRealmServerPort = 3724\nBindIP = \"0.0.0.0\"\n  Spaced  =  x y  \nFlag=1\nRealmServerPort = 3725\n",
        );
        assert_eq!(cfg.value("RealmServerPort", 0u16), 3725);
        assert_eq!(cfg.get("BindIP"), Some("0.0.0.0"));
        assert_eq!(cfg.get("Spaced"), Some("x y"));
        assert!(cfg.flag("Flag", false));
        assert!(!cfg.flag("Missing", false));
        assert_eq!(cfg.value("Bad", 7u32), 7);
        assert_eq!(cfg.string("Missing", "d"), "d");
    }
}
