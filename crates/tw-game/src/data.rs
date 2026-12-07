/*!
 * @brief All static game data the game systems read, loaded once at startup.
 */

use std::collections::{HashMap, HashSet};
use std::path::Path;

use tw_data::dbc::DbcFile;
use tw_db::mysql::Pool;
use tw_db::mysql::prelude::Queryable;

use crate::spell::SpellStore;
use crate::spell_maps::SpellMaps;
use crate::spellbook::BookData;

/** @brief Opens a DBC with the format the C++ server loads it with. */
pub fn open_dbc(dir: &Path, name: &str) -> Result<DbcFile, String> {
    let format = tw_data::dbc_formats::DBC_FILES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, f)| *f)
        .ok_or_else(|| format!("no format for {name}"))?;
    DbcFile::open(dir.join(name), format).map_err(|e| format!("{name}: {e}"))
}

/** @brief Spells, spell relations, default spells per race and class, skill tiers. */
pub struct GameData {
    pub spells: SpellStore,
    pub maps: SpellMaps,
    pub default_spells: HashMap<(u8, u8), Vec<u32>>,
    pub skill_tiers: HashSet<u32>,
}

impl GameData {
    /** @brief Loads everything from the DBC directory and the world database. */
    pub fn load(dbc_dir: &Path, world: &Pool) -> Result<Self, String> {
        let spells = SpellStore::load(world)?;
        let maps = SpellMaps::load(dbc_dir, world, &spells)?;
        let mut c = world.get_conn().map_err(|e| e.to_string())?;
        let mut default_spells: HashMap<(u8, u8), Vec<u32>> = HashMap::new();
        let rows: Vec<(u8, u8, u32)> =
            c.query("SELECT race, class, spell FROM playercreateinfo_spell").map_err(|e| e.to_string())?;
        for (race, class, spell) in rows {
            if spells.get(spell).is_some() {
                default_spells.entry((race, class)).or_default().push(spell);
            }
        }
        let tiers = open_dbc(dbc_dir, "SkillTiers.dbc")?;
        let skill_tiers = (0..tiers.len()).map(|r| tiers.u32(r, 0)).collect();
        Ok(Self { spells, maps, default_spells, skill_tiers })
    }

    /** @brief The view the spell book works with. */
    pub fn book(&self) -> BookData<'_> {
        BookData {
            spells: &self.spells,
            maps: &self.maps,
            default_spells: &self.default_spells,
            skill_tiers: &self.skill_tiers,
        }
    }
}
