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
use crate::spell_rules::SpellRules;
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

/** @brief SpellItemEnchantment.dbc: per effect (type, amount, spell or stat). */
#[derive(Clone, Copy, Debug, Default)]
pub struct Enchantment {
    pub kind: [u32; 3],
    pub amount: [u32; 3],
    pub spell: [u32; 3],
}

/** @brief ItemSet.dbc: bonus spells with item thresholds, skill requirement. */
#[derive(Clone, Copy, Debug, Default)]
pub struct ItemSet {
    pub spells: [u32; 8],
    pub thresholds: [u32; 8],
    pub required_skill: u32,
    pub required_skill_value: u32,
}

/** @brief Spells, spell relations, default spells per race and class, skill tiers. */
pub struct GameData {
    pub spells: SpellStore,
    pub maps: SpellMaps,
    pub rules: SpellRules,
    /** @brief `spell_proc_event` with rank fill. */
    pub procs: crate::proc_event::ProcEvents,
    pub default_spells: HashMap<(u8, u8), Vec<u32>>,
    pub skill_tiers: HashSet<u32>,
    pub enchantments: HashMap<u32, Enchantment>,
    pub item_sets: HashMap<u32, ItemSet>,
    /** @brief `player_levelstats`: (race, class, level) -> str, agi, sta, int, spi. */
    pub level_stats: HashMap<(u8, u8, u32), [u32; 5]>,
    /** @brief `player_classlevelstats`: (class, level) -> base health, base mana. */
    pub class_level_stats: HashMap<(u8, u32), (u32, u32)>,
    /** @brief SpellShapeshiftForm.dbc flags1 per form. */
    pub shapeshift_flags: HashMap<u32, u32>,
    /** @brief SpellShapeshiftForm.dbc creatureType per form (<= 0: the race's type). */
    pub shapeshift_creature_type: HashMap<u32, i32>,
    /** @brief ChrRaces.dbc creatureType per race. */
    pub race_creature_type: HashMap<u32, u32>,
    /** @brief Cast times, ranges and radii. */
    pub cast: crate::cast::CastData,
}

impl GameData {
    /** @brief Loads everything from the DBC directory and the world database. */
    pub fn load(dbc_dir: &Path, world: &Pool) -> Result<Self, String> {
        let spells = SpellStore::load(world)?;
        let maps = SpellMaps::load(dbc_dir, world, &spells)?;
        let rules = SpellRules::load(dbc_dir, world, &spells, &maps)?;
        let procs = crate::proc_event::ProcEvents::load(world, &spells, &maps)?;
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
        let ench = open_dbc(dbc_dir, "SpellItemEnchantment.dbc")?;
        let enchantments = (0..ench.len())
            .map(|r| {
                let e = Enchantment {
                    kind: std::array::from_fn(|k| ench.u32(r, 1 + k)),
                    amount: std::array::from_fn(|k| ench.u32(r, 4 + k)),
                    spell: std::array::from_fn(|k| ench.u32(r, 10 + k)),
                };
                (ench.u32(r, 0), e)
            })
            .collect();
        let sets = open_dbc(dbc_dir, "ItemSet.dbc")?;
        let item_sets = (0..sets.len())
            .map(|r| {
                let e = ItemSet {
                    spells: std::array::from_fn(|k| sets.u32(r, 27 + k)),
                    thresholds: std::array::from_fn(|k| sets.u32(r, 35 + k)),
                    required_skill: sets.u32(r, 43),
                    required_skill_value: sets.u32(r, 44),
                };
                (sets.u32(r, 0), e)
            })
            .collect();
        type LevelRow = (u8, u8, u32, u32, u32, u32, u32, u32);
        let rows: Vec<LevelRow> = c
            .query("SELECT race, class, level, str, agi, sta, inte, spi FROM player_levelstats")
            .map_err(|e| e.to_string())?;
        let level_stats = rows.into_iter().map(|(r, c, l, a, b, d, e, g)| ((r, c, l), [a, b, d, e, g])).collect();
        let rows: Vec<(u8, u32, u32, u32)> = c
            .query("SELECT class, level, basehp, basemana FROM player_classlevelstats")
            .map_err(|e| e.to_string())?;
        let class_level_stats = rows.into_iter().map(|(c, l, h, m)| ((c, l), (h, m))).collect();
        let forms = open_dbc(dbc_dir, "SpellShapeshiftForm.dbc")?;
        let shapeshift_flags = (0..forms.len()).map(|r| (forms.u32(r, 0), forms.u32(r, 11))).collect();
        let shapeshift_creature_type = (0..forms.len()).map(|r| (forms.u32(r, 0), forms.u32(r, 12) as i32)).collect();
        let races = open_dbc(dbc_dir, "ChrRaces.dbc")?;
        let race_creature_type = (0..races.len()).map(|r| (races.u32(r, 0), races.u32(r, 9))).collect();
        Ok(Self {
            spells,
            maps,
            rules,
            procs,
            default_spells,
            skill_tiers,
            enchantments,
            item_sets,
            level_stats,
            class_level_stats,
            shapeshift_flags,
            shapeshift_creature_type,
            race_creature_type,
            cast: crate::cast::CastData::load(dbc_dir)?,
        })
    }

    /** @brief `Unit::GetCreatureType` of a player: the form's type, else the race's, else humanoid. */
    pub fn player_creature_type(&self, race: u32, form: u32) -> u32 {
        match self.shapeshift_creature_type.get(&form) {
            Some(&t) if t > 0 => t as u32,
            _ => self.race_creature_type.get(&race).copied().unwrap_or(7),
        }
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
