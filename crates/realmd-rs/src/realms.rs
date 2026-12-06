/*!
 * @brief The realm list, read from `realmlist` and refreshed periodically, as `RealmList.cpp` does.
 */

use std::sync::RwLock;

use tw_auth::packets::{RealmEntry, realm_flag};
use tw_db::mysql::prelude::Queryable;
use tw_db::mysql::{Pool, params};

/** @brief Lowest client build the server accepts (Turtle WoW 1.18.1). */
pub const MIN_BUILD: u16 = 7272;

/** @brief Version shown in a realm name when the realm has the SPECIFY_BUILD flag. */
const VERSION_TEXT: &str = " (1,18,1)";

/** @brief Columns of a `realmlist` row: id, name, address, port, icon, flags, timezone, security, population. */
type RealmRow = (u32, String, String, u32, u8, u8, u8, u8, f32);

/** @brief One row of `realmlist`. */
#[derive(Debug, Clone)]
pub struct Realm {
    pub id: u32,
    pub name: String,
    pub address: String,
    pub icon: u8,
    pub flags: u8,
    pub timezone: u8,
    pub allowed_security: u8,
    pub population: f32,
}

/** @brief Realms sorted by name, as the C++ `std::map<std::string, Realm>` keeps them. */
pub struct RealmCache {
    pool: Pool,
    realms: RwLock<Vec<Realm>>,
}

impl RealmCache {
    /** @brief Empty cache bound to the login database. */
    pub fn new(pool: Pool) -> Self {
        Self {
            pool,
            realms: RwLock::new(Vec::new()),
        }
    }

    /** @brief Number of realms listed. */
    pub fn len(&self) -> usize {
        self.realms.read().expect("lock").len()
    }

    /** @brief Re-reads the realms that are not flagged invalid. */
    pub fn refresh(&self) -> Result<(), tw_db::mysql::Error> {
        let mut conn = self.pool.get_conn()?;
        let rows: Vec<RealmRow> = conn.query(
            "SELECT id, name, address, port, icon, realmflags, timezone, allowedSecurityLevel, population \
             FROM realmlist WHERE (realmflags & 1) = 0",
        )?;
        let mut realms: Vec<Realm> = rows
            .into_iter()
            .map(
                |(id, name, address, port, icon, flags, timezone, allowed_security, population)| {
                    Realm {
                        id,
                        name,
                        address: format!("{address}:{port}"),
                        icon,
                        flags: flags
                            & (realm_flag::OFFLINE
                                | realm_flag::NEW_PLAYERS
                                | realm_flag::RECOMMENDED
                                | realm_flag::SPECIFY_BUILD),
                        timezone,
                        allowed_security,
                        population,
                    }
                },
            )
            .collect();
        realms.sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
        realms.dedup_by(|a, b| a.name == b.name);
        *self.realms.write().expect("lock") = realms;
        Ok(())
    }

    /** @brief The list for one account: its character counts, and realms shown offline when out of reach. */
    pub fn entries_for(
        &self,
        account: u32,
        security: u8,
        build: u16,
    ) -> Result<Vec<RealmEntry>, tw_db::mysql::Error> {
        let realms = self.realms.read().expect("lock").clone();
        let mut conn = self.pool.get_conn()?;
        let mut out = Vec::with_capacity(realms.len());
        for realm in realms {
            let characters: Option<u8> = conn.exec_first(
                "SELECT numchars FROM realmcharacters WHERE realmid = :realm AND acctid = :account",
                params! { "realm" => realm.id, "account" => account },
            )?;
            let mut name = realm.name.clone();
            if realm.flags & realm_flag::SPECIFY_BUILD != 0 {
                name.push_str(VERSION_TEXT);
            }
            let mut flags = realm.flags;
            if build != MIN_BUILD || realm.allowed_security > security {
                flags |= realm_flag::OFFLINE;
            }
            out.push(RealmEntry {
                icon: u32::from(realm.icon),
                flags,
                name,
                address: realm.address,
                population: realm.population,
                characters: characters.unwrap_or(0),
                timezone: realm.timezone,
            });
        }
        Ok(out)
    }
}
