/*!
 * @brief Creature loot as `LootMgr` makes it: loot tables with grouped, referenced and quest entries, the
 * rolls of `LootTemplate::Process` in C++ order, money, random item properties, and the loot window
 * (`LootView`) for a solo owner.
 *
 * Conditions: only team conditions are evaluated; an item behind any other condition never shows (the
 * condition engine is not ported). Quest drops show only to players with the quest (`has_quest_for_item`).
 */

use std::collections::{HashMap, HashSet};
use std::path::Path;

use tw_common::rng::MtRand;
use tw_data::dbc::DbcFile;
use tw_db::mysql::prelude::Queryable;
use tw_db::mysql::{Pool, Row};

use crate::item::ItemData;

/** @brief Items a loot shows at most (`MAX_NR_LOOT_ITEMS`). */
pub const MAX_NR_LOOT_ITEMS: usize = 16;
/** @brief Quest items a loot holds at most (`MAX_NR_QUEST_ITEMS`). */
pub const MAX_NR_QUEST_ITEMS: usize = 32;
/** @brief `ITEM_FLAG_PARTY_LOOT`: every looter gets one. */
const ITEM_FLAG_PARTY_LOOT: u32 = 0x0000_0800;
/** @brief `CONDITION_TEAM`. */
const CONDITION_TEAM: u32 = 6;
/** @brief `LOOT_SLOT_TYPE_ALLOW_LOOT`. */
const LOOT_SLOT_TYPE_ALLOW_LOOT: u8 = 0;
/** @brief `LOOT_CORPSE`. */
pub const LOOT_CORPSE: u8 = 1;

/** @brief `Rate.Drop.*` settings. */
#[derive(Clone, Debug)]
pub struct DropRates {
    /** @brief By item quality, poor to artifact. */
    pub quality: [f32; 7],
    /** @brief Referenced templates. */
    pub referenced: f32,
    /** @brief Money. */
    pub money: f32,
}

impl Default for DropRates {
    fn default() -> Self {
        Self { quality: [1.0; 7], referenced: 1.0, money: 1.0 }
    }
}

/** @brief One loot table row (`LootStoreItem`). */
#[derive(Clone, Debug)]
pub struct LootStoreItem {
    pub itemid: u32,
    pub chance: f32,
    pub group: u8,
    pub condition_id: u16,
    pub mincount_or_ref: i32,
    pub maxcount: u8,
    pub needs_quest: bool,
}

/** @brief A group: one of its entries drops at most (`LootTemplate::LootGroup`). */
#[derive(Clone, Debug, Default)]
struct LootGroup {
    explicitly_chanced: Vec<LootStoreItem>,
    equal_chanced: Vec<LootStoreItem>,
    has_conditional_equal_chanced: bool,
}

/** @brief Entries of one loot id (`LootTemplate`). */
#[derive(Clone, Debug, Default)]
pub struct LootTemplate {
    entries: Vec<LootStoreItem>,
    groups: Vec<LootGroup>,
}

/** @brief One rolled item (`LootItem`). */
#[derive(Clone, Debug)]
pub struct LootItem {
    pub itemid: u32,
    pub count: u32,
    pub random_property_id: i32,
    pub condition_id: u16,
    pub freeforall: bool,
    pub needs_quest: bool,
    pub is_looted: bool,
    pub is_blocked: bool,
}

/** @brief A generated loot (`Loot`), personal to its owner. */
#[derive(Clone, Debug, Default)]
pub struct Loot {
    pub items: Vec<LootItem>,
    pub quest_items: Vec<LootItem>,
    pub gold: u32,
    pub unlooted_count: u32,
    /** @brief Per looter: indices into `quest_items` it may see, with its own looted mark. */
    pub player_quest_items: HashMap<u32, Vec<(usize, bool)>>,
    /** @brief Per looter: free-for-all items (indices into `items`). */
    pub player_ffa_items: HashMap<u32, Vec<(usize, bool)>>,
    /** @brief Per looter: conditional items (indices into `items`). */
    pub player_conditional_items: HashMap<u32, Vec<(usize, bool)>>,
    /** @brief Looting team (`SetTeam`). */
    pub team: u32,
}

/** @brief What a looter's state says about items (quests and conditions). */
pub trait Looter {
    /** @brief GUID low part. */
    fn guid_low(&self) -> u32;
    /** @brief `HasQuestForItem`: an active quest still needs the item. */
    fn has_quest_for_item(&self, item: u32) -> bool;
    /** @brief `GetQuestStatus(quest) != QUEST_STATUS_NONE`. */
    fn knows_quest(&self, quest: u32) -> bool;
}

/** @brief Loot tables, enchantment rolls and rates. */
pub struct LootTables {
    creature: HashMap<u32, LootTemplate>,
    reference: HashMap<u32, LootTemplate>,
    random_enchants: HashMap<u32, Vec<(u32, f32)>>,
    random_property_ids: HashSet<u32>,
    /** @brief Condition id -> (type, value1). */
    conditions: HashMap<u32, (u32, i32)>,
    pub rates: DropRates,
}

/** @brief Reads a column like C++ `Field` (defaults on NULL). */
fn col<T: tw_db::mysql::prelude::FromValue + Default>(row: &mut Row, i: usize) -> T {
    row.take_opt(i).and_then(Result::ok).unwrap_or_default()
}

/** @brief `LootStore::LoadLootTable` with its validity checks (rows that fail are skipped, as in C++). */
fn load_store(
    c: &mut tw_db::mysql::PooledConn, table: &str, items: &ItemData, conditions: &HashMap<u32, (u32, i32)>,
) -> Result<HashMap<u32, LootTemplate>, String> {
    let rows: Vec<Row> = c
        .query(format!(
            "SELECT entry, item, ChanceOrQuestChance, groupid, mincountOrRef, maxcount, condition_id FROM {table}"
        ))
        .map_err(|e| e.to_string())?;
    let mut out: HashMap<u32, LootTemplate> = HashMap::new();
    for mut r in rows {
        let entry: u32 = col(&mut r, 0);
        let chance_or_quest: f32 = col(&mut r, 2);
        let maxcount: u32 = col(&mut r, 5);
        let mincount_or_ref: i32 = col(&mut r, 4);
        // C++ reads the column as uint16, so larger ids wrap.
        let condition_id = col::<u32>(&mut r, 6) as u16;
        if maxcount > u32::from(u8::MAX) || (mincount_or_ref < 0 && condition_id != 0) {
            continue;
        }
        if condition_id != 0 && !conditions.contains_key(&u32::from(condition_id)) {
            continue;
        }
        let item = LootStoreItem {
            itemid: col(&mut r, 1),
            chance: chance_or_quest.abs(),
            group: col::<u32>(&mut r, 3) as u8,
            condition_id,
            mincount_or_ref,
            maxcount: maxcount as u8,
            needs_quest: chance_or_quest < 0.0,
        };
        if !valid(&item, items) {
            continue;
        }
        let t = out.entry(entry).or_default();
        if item.group > 0 && item.mincount_or_ref > 0 {
            let g = usize::from(item.group);
            if g >= t.groups.len() {
                t.groups.resize(g, LootGroup::default());
            }
            let group = &mut t.groups[g - 1];
            if item.chance != 0.0 {
                group.explicitly_chanced.push(item);
            } else {
                group.has_conditional_equal_chanced |= item.condition_id != 0;
                group.equal_chanced.push(item);
            }
        } else {
            t.entries.push(item);
        }
    }
    Ok(out)
}

/** @brief `LootStoreItem::IsValid`. */
fn valid(i: &LootStoreItem, items: &ItemData) -> bool {
    if i.group >= 1 << 7 || i.mincount_or_ref == 0 {
        return false;
    }
    if i.mincount_or_ref > 0 {
        items.templates.contains_key(&i.itemid)
            && !(i.chance == 0.0 && i.group == 0)
            && !(i.chance != 0.0 && i.chance < 0.000_001)
            && i32::from(i.maxcount) >= i.mincount_or_ref
    } else {
        i.needs_quest || i.chance != 0.0
    }
}

impl LootTables {
    /** @brief Loads creature and reference loot, `item_enchantment_template`, conditions and ItemRandomProperties.dbc. */
    pub fn load(dbc_dir: &Path, world: &Pool, items: &ItemData, rates: DropRates) -> Result<Self, String> {
        let e = |e: tw_db::mysql::Error| e.to_string();
        let mut c = world.get_conn().map_err(e)?;
        let conditions: HashMap<u32, (u32, i32)> = c
            .query::<(u32, i32, i32), _>("SELECT condition_entry, type, value1 FROM conditions")
            .map_err(e)?
            .into_iter()
            .map(|(id, t, v)| (id, (t as u32, v)))
            .collect();
        let creature = load_store(&mut c, "creature_loot_template", items, &conditions)?;
        let reference = load_store(&mut c, "reference_loot_template", items, &conditions)?;
        let mut random_enchants: HashMap<u32, Vec<(u32, f32)>> = HashMap::new();
        for (entry, ench, chance) in
            c.query::<(u32, u32, f32), _>("SELECT entry, ench, chance FROM item_enchantment_template").map_err(e)?
        {
            if chance > 0.000_001 && chance <= 100.0 {
                random_enchants.entry(entry).or_default().push((ench, chance));
            }
        }
        let name = "ItemRandomProperties.dbc";
        let format = tw_data::dbc_formats::DBC_FILES
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, f)| *f)
            .ok_or_else(|| format!("no format for {name}"))?;
        let dbc = DbcFile::open(dbc_dir.join(name), format).map_err(|e| format!("{name}: {e}"))?;
        let random_property_ids = (0..dbc.len()).map(|r| dbc.u32(r, 0)).collect();
        Ok(Self { creature, reference, random_enchants, random_property_ids, conditions, rates })
    }

    /** @brief Whether a creature loot id has rows. */
    pub fn has_creature_loot(&self, loot_id: u32) -> bool {
        self.creature.contains_key(&loot_id)
    }

    /** @brief `AllowedForTeam`: a team condition must match; a missing condition fails. */
    fn allowed_for_team(&self, i: &LootStoreItem, team: u32) -> bool {
        if i.condition_id == 0 {
            return true;
        }
        match self.conditions.get(&u32::from(i.condition_id)) {
            None => false,
            Some(&(CONDITION_TEAM, t)) => t as u32 == team,
            Some(_) => true,
        }
    }

    /** @brief `LootStoreItem::Roll`. */
    fn roll(&self, i: &LootStoreItem, rate: bool, items: &ItemData, rng: &mut MtRand) -> bool {
        if i.chance >= 100.0 {
            return true;
        }
        if i.mincount_or_ref < 0 {
            let chance = i.chance * if rate { self.rates.referenced } else { 1.0 };
            return f64::from(chance) > rng.rand_chance();
        }
        let quality = items.templates.get(&i.itemid).map(|t| t.quality as usize);
        let modifier = match quality {
            Some(q) if rate => self.rates.quality.get(q).copied().unwrap_or(1.0),
            _ => 1.0,
        };
        // No SPELL_AURA_MOD_GATHERING_ITEM_CHANCE yet: the aura term is 100 / 100.
        f64::from(i.chance * modifier * (100.0 + 0.0) / 100.0) > rng.rand_chance()
    }

    /** @brief `LootGroup::Roll`. */
    fn roll_group<'g>(&self, g: &'g LootGroup, team: u32, rng: &mut MtRand) -> Option<&'g LootStoreItem> {
        if !g.explicitly_chanced.is_empty() {
            let mut roll = (rng.rand_chance()) as f32;
            for i in &g.explicitly_chanced {
                if !self.allowed_for_team(i, team) {
                    continue;
                }
                if i.chance >= 100.0 {
                    return Some(i);
                }
                roll -= i.chance * (100.0 + 0.0) / 100.0;
                if roll < 0.0 {
                    return Some(i);
                }
            }
        }
        if !g.equal_chanced.is_empty() {
            // A solo looter has a team, never TEAM_CROSSFACTION.
            if !g.has_conditional_equal_chanced {
                let n = g.equal_chanced.len() as i32;
                return g.equal_chanced.get(rng.irand(0, n - 1) as usize);
            }
            let ok: Vec<usize> =
                (0..g.equal_chanced.len()).filter(|&k| self.allowed_for_team(&g.equal_chanced[k], team)).collect();
            if !ok.is_empty() {
                return Some(&g.equal_chanced[ok[rng.urand(0, ok.len() as u32 - 1) as usize]]);
            }
        }
        None
    }

    /** @brief `LootTemplate::Process`; `group` > 0 processes one group of a referenced template. */
    fn process(&self, t: &LootTemplate, loot: &mut Loot, items: &ItemData, rng: &mut MtRand, group: u8) {
        if group > 0 {
            if let Some(g) = t.groups.get(usize::from(group) - 1)
                && let Some(i) = self.roll_group(g, loot.team, rng)
            {
                self.add_item(loot, i, items, rng);
            }
            return;
        }
        for i in &t.entries {
            if !self.roll(i, true, items, rng) {
                continue;
            }
            if i.mincount_or_ref < 0 {
                let Some(r) = self.reference.get(&(i.mincount_or_ref.unsigned_abs())) else { continue };
                for _ in 0..i.maxcount {
                    self.process(r, loot, items, rng, i.group);
                }
            } else {
                self.add_item(loot, i, items, rng);
            }
        }
        for g in &t.groups {
            if let Some(i) = self.roll_group(g, loot.team, rng) {
                self.add_item(loot, i, items, rng);
            }
        }
    }

    /** @brief `Loot::AddItem` with the `LootItem` constructor (count roll, then random property roll). */
    fn add_item(&self, loot: &mut Loot, i: &LootStoreItem, items: &ItemData, rng: &mut MtRand) {
        let proto = items.templates.get(&i.itemid);
        let make = |rng: &mut MtRand| LootItem {
            itemid: i.itemid,
            freeforall: proto.is_some_and(|p| p.flags & ITEM_FLAG_PARTY_LOOT != 0),
            needs_quest: i.needs_quest,
            count: rng.urand(i.mincount_or_ref as u32, u32::from(i.maxcount)),
            random_property_id: self.random_property(proto.map_or(0, |p| p.random_property), rng),
            condition_id: i.condition_id,
            is_looted: false,
            is_blocked: false,
        };
        if i.needs_quest {
            if loot.quest_items.len() < MAX_NR_QUEST_ITEMS {
                let item = make(rng);
                loot.quest_items.push(item);
            }
        } else if loot.items.len() < MAX_NR_LOOT_ITEMS {
            let item = make(rng);
            loot.items.push(item);
            if i.condition_id == 0 && !proto.is_some_and(|p| p.flags & ITEM_FLAG_PARTY_LOOT != 0) {
                loot.unlooted_count += 1;
            }
        }
    }

    /** @brief `Item::GenerateItemRandomPropertyId` through `GetItemEnchantMod`. */
    fn random_property(&self, random_property: u32, rng: &mut MtRand) -> i32 {
        if random_property == 0 {
            return 0;
        }
        let Some(list) = self.random_enchants.get(&random_property) else { return 0 };
        let roll = rng.rand_chance();
        let mut count = 0f32;
        let mut pick = None;
        for &(ench, chance) in list {
            count += chance;
            if f64::from(count) > roll {
                pick = Some(ench);
                break;
            }
        }
        if pick.is_none() {
            // Only when the chances add up to less than 100%.
            let roll = rng.irand(0, (count * 100.0).floor() as i32 + 1) as f32 / 100.0;
            count = 0.0;
            for &(ench, chance) in list {
                count += chance;
                if count > roll {
                    pick = Some(ench);
                    break;
                }
            }
        }
        match pick {
            Some(id) if self.random_property_ids.contains(&id) => id as i32,
            _ => 0,
        }
    }

    /**
     * @brief The corpse loot of a creature killed by a solo looter: `FillLoot` (template rolls, then the
     * owner's quest, free-for-all and conditional lists) and `GenerateMoneyLoot`.
     */
    pub fn creature_loot(
        &self, loot_id: u32, gold: (u32, u32), team: u32, looter: &dyn Looter, items: &ItemData, rng: &mut MtRand,
    ) -> Loot {
        let mut loot = Loot { team, ..Default::default() };
        if loot_id != 0
            && let Some(t) = self.creature.get(&loot_id)
        {
            self.process(t, &mut loot, items, rng, 0);
            self.fill_not_normal_loot_for(&mut loot, looter, items);
        }
        let (min, max) = gold;
        if max > 0 {
            loot.gold = if max <= min {
                (max as f32 * self.rates.money) as u32
            } else if max - min < 32700 {
                (rng.urand(min, max) as f32 * self.rates.money) as u32
            } else {
                ((rng.urand(min >> 8, max >> 8) as f32 * self.rates.money) as u32) << 8
            };
        }
        loot
    }

    /** @brief `LootItem::AllowedForPlayer`. */
    pub fn allowed_for_player(&self, i: &LootItem, looter: &dyn Looter, items: &ItemData) -> bool {
        if i.condition_id != 0 {
            match self.conditions.get(&u32::from(i.condition_id)) {
                Some(&(CONDITION_TEAM, _)) => {}
                _ => return false,
            }
        }
        let Some(proto) = items.templates.get(&i.itemid) else { return false };
        if i.needs_quest {
            return looter.has_quest_for_item(i.itemid);
        }
        // Quest starters of accepted non-repeatable quests are hidden; repeatability is not loaded yet.
        !(proto.start_quest != 0 && looter.knows_quest(proto.start_quest) && !looter.has_quest_for_item(i.itemid))
    }

    /** @brief `Loot::FillNotNormalLootFor`: quest, free-for-all and conditional lists of one looter. */
    fn fill_not_normal_loot_for(&self, loot: &mut Loot, looter: &dyn Looter, items: &ItemData) {
        let me = looter.guid_low();
        if loot.items.len() < MAX_NR_LOOT_ITEMS {
            let mut ql = Vec::new();
            for k in 0..loot.quest_items.len() {
                let item = &loot.quest_items[k];
                if !item.is_looted && self.allowed_for_player(item, looter, items) {
                    ql.push((k, false));
                    if item.freeforall || !item.is_blocked {
                        loot.unlooted_count += 1;
                    }
                    loot.quest_items[k].is_blocked = true;
                    if loot.items.len() + ql.len() == MAX_NR_LOOT_ITEMS {
                        break;
                    }
                }
            }
            if !ql.is_empty() {
                loot.player_quest_items.insert(me, ql);
            }
        }
        let ffa: Vec<(usize, bool)> = (0..loot.items.len())
            .filter(|&k| {
                let i = &loot.items[k];
                !i.is_looted && i.freeforall && self.allowed_for_player(i, looter, items)
            })
            .map(|k| (k, false))
            .collect();
        loot.unlooted_count += ffa.len() as u32;
        if !ffa.is_empty() {
            loot.player_ffa_items.insert(me, ffa);
        }
        let conditional: Vec<(usize, bool)> = (0..loot.items.len())
            .filter(|&k| {
                let i = &loot.items[k];
                !i.is_looted && !i.freeforall && i.condition_id != 0 && self.allowed_for_player(i, looter, items)
            })
            .map(|k| (k, false))
            .collect();
        loot.unlooted_count += conditional.len() as u32;
        if !conditional.is_empty() {
            loot.player_conditional_items.insert(me, conditional);
        }
    }

    /**
     * @brief SMSG_LOOT_RESPONSE body after the GUID and loot type, for the owner (`LootView` with
     * OWNER_PERMISSION): gold, item count, then (slot, item, count, display, 0, random property, slot type).
     */
    pub fn view(&self, loot: &Loot, looter: &dyn Looter, items: &ItemData) -> Vec<u8> {
        let mut b = loot.gold.to_le_bytes().to_vec();
        b.push(0);
        let mut shown = 0u8;
        let mut put = |b: &mut Vec<u8>, slot: usize, i: &LootItem| {
            b.push(slot as u8);
            b.extend_from_slice(&i.itemid.to_le_bytes());
            b.extend_from_slice(&i.count.to_le_bytes());
            b.extend_from_slice(&items.templates.get(&i.itemid).map_or(0, |t| t.display_id).to_le_bytes());
            b.extend_from_slice(&0u32.to_le_bytes());
            b.extend_from_slice(&i.random_property_id.to_le_bytes());
            b.push(LOOT_SLOT_TYPE_ALLOW_LOOT);
            shown += 1;
        };
        for (k, i) in loot.items.iter().enumerate() {
            if !i.is_looted && !i.freeforall && self.allowed_for_player(i, looter, items) {
                put(&mut b, k, i);
            }
        }
        let me = looter.guid_low();
        if let Some(list) = loot.player_quest_items.get(&me) {
            for (n, &(k, looted)) in list.iter().enumerate() {
                let i = &loot.quest_items[k];
                if !looted && !i.is_looted {
                    put(&mut b, loot.items.len() + n, i);
                }
            }
        }
        if let Some(list) = loot.player_ffa_items.get(&me) {
            for &(k, looted) in list {
                if !looted && !loot.items[k].is_looted {
                    put(&mut b, k, &loot.items[k]);
                }
            }
        }
        if let Some(list) = loot.player_conditional_items.get(&me) {
            for &(k, looted) in list {
                // GetSlotTypeForSharedLoot for the owner: allowed while not looted.
                if !looted {
                    put(&mut b, k, &loot.items[k]);
                }
            }
        }
        b[4] = shown;
        b
    }
}

impl Loot {
    /** @brief Nothing left to take (`isLooted`: no gold and every counted item taken). */
    pub fn is_looted(&self) -> bool {
        self.gold == 0 && self.unlooted_count == 0
    }
}
