/*!
 * @brief Item templates and SMSG_ITEM_QUERY_SINGLE_RESPONSE (`HandleItemQuerySingleOpcode`). Item data
 * mining protection is off on this server, so every item answers. Load-time corrections of
 * `ObjectMgr::LoadItemPrototypes` are ported as far as the oracle comparison needs them.
 */

use std::collections::HashMap;

use tw_db::mysql::prelude::Queryable;
use tw_db::mysql::{Pool, Row};
use tw_proto::opcodes::SMSG_ITEM_QUERY_SINGLE_RESPONSE;
use tw_proto::{Packet, Writer};

/** @brief `ITEM_CLASS_CONSUMABLE`: the client knows only subclass 0 for it. */
const ITEM_CLASS_CONSUMABLE: u32 = 0;

/** @brief An item spell slot. */
#[derive(Clone, Copy, Debug, Default)]
pub struct ItemSpell {
    pub id: u32,
    pub trigger: u32,
    pub charges: i32,
    pub cooldown: i32,
    pub category: u32,
    pub category_cooldown: i32,
}

/** @brief The `item_template` columns the query answer carries. */
#[derive(Clone, Debug, Default)]
pub struct ItemTemplate {
    pub entry: u32,
    pub class: u32,
    pub subclass: u32,
    pub name: String,
    pub description: String,
    pub display_id: u32,
    pub quality: u32,
    pub flags: u32,
    pub buy_price: u32,
    pub sell_price: u32,
    pub inventory_type: u32,
    pub allowable_class: i32,
    pub allowable_race: i32,
    pub item_level: u32,
    pub required_level: u32,
    pub required_skill: u32,
    pub required_skill_rank: u32,
    pub required_spell: u32,
    pub required_honor_rank: u32,
    pub required_city_rank: u32,
    pub required_reputation_faction: u32,
    pub required_reputation_rank: u32,
    pub max_count: i32,
    pub stackable: i32,
    pub container_slots: u32,
    pub stats: [(u32, i32); 10],
    pub delay: u32,
    pub range_mod: f32,
    pub ammo_type: u32,
    pub damage: [(f32, f32, u32); 5],
    pub block: u32,
    /** @brief Armor, holy, fire, nature, frost, shadow, arcane. */
    pub resistances: [i32; 7],
    pub spells: [ItemSpell; 5],
    pub bonding: u32,
    pub page_text: u32,
    pub page_language: u32,
    pub page_material: u32,
    pub start_quest: u32,
    pub lock_id: u32,
    pub material: i32,
    pub sheath: u32,
    pub random_property: u32,
    pub set_id: u32,
    pub max_durability: u32,
    pub area: u32,
    pub map: u32,
    pub bag_family: u32,
}

/** @brief Cooldown data of a spell (`spell_template`): recovery time, category, category recovery time. */
type SpellCooldowns = (u32, u32, u32);

/** @brief Item templates and the spell data their answers need. */
pub struct ItemData {
    pub templates: HashMap<u32, ItemTemplate>,
    spells: HashMap<u32, SpellCooldowns>,
}

/** @brief Column `i` of a row, or the type's default for NULL or a failed conversion. */
fn col<T: tw_db::mysql::prelude::FromValue + Default>(row: &mut Row, i: usize) -> T {
    row.take_opt(i).and_then(Result::ok).unwrap_or_default()
}

impl ItemData {
    /** @brief Loads every item template and the cooldown columns of every spell. */
    pub fn load(world: &Pool) -> Result<Self, String> {
        let e = |e: tw_db::mysql::Error| e.to_string();
        let mut c = world.get_conn().map_err(e)?;
        let mut spells: HashMap<u32, SpellCooldowns> = c
            .query_map(
                "SELECT entry, recoveryTime, category, categoryRecoveryTime FROM spell_template",
                |(id, r, cat, cr): (u32, u32, u32, u32)| (id, (r, cat, cr)),
            )
            .map_err(e)?
            .into_iter()
            .collect();
        // SpellModMgr::LoadSpellMods with ENABLE_INSERT_NEW_SPELLS: a `spell_mod` row for a missing spell
        // (below the highest template id) creates an empty spell; -1 means "keep".
        let max_id = spells.keys().copied().max().unwrap_or(0);
        let mods: Vec<(u32, i64, i64, i64)> = c
            .query("SELECT Id, Category, RecoveryTime, CategoryRecoveryTime FROM spell_mod")
            .map_err(e)?;
        for (id, category, recovery, category_recovery) in mods {
            if id > max_id {
                continue;
            }
            let entry = spells.entry(id).or_insert((0, 0, 0));
            let explicit = |v: i64, field: &mut u32| {
                if v != -1 {
                    *field = v as u32;
                }
            };
            explicit(recovery, &mut entry.0);
            explicit(category, &mut entry.1);
            explicit(category_recovery, &mut entry.2);
        }
        let factions: std::collections::HashSet<u32> = c
            .query("SELECT id FROM faction")
            .map_err(e)?
            .into_iter()
            .collect();
        let mut stat_cols = String::new();
        for i in 1..=10 {
            stat_cols += &format!("stat_type{i}, stat_value{i}, ");
        }
        let mut dmg_cols = String::new();
        for i in 1..=5 {
            dmg_cols += &format!("dmg_min{i}, dmg_max{i}, dmg_type{i}, ");
        }
        let mut spell_cols = String::new();
        for i in 1..=5 {
            spell_cols += &format!(
                "spellid_{i}, spelltrigger_{i}, spellcharges_{i}, spellcooldown_{i}, spellcategory_{i}, \
                 spellcategorycooldown_{i}, "
            );
        }
        let sql = format!(
            "SELECT entry, class, subclass, name, description, display_id, quality, flags, buy_price, \
             sell_price, inventory_type, allowable_class, allowable_race, item_level, required_level, \
             required_skill, required_skill_rank, required_spell, required_honor_rank, required_city_rank, \
             required_reputation_faction, required_reputation_rank, max_count, stackable, container_slots, \
             {stat_cols}delay, range_mod, ammo_type, {dmg_cols}block, armor, holy_res, fire_res, nature_res, \
             frost_res, shadow_res, arcane_res, {spell_cols}bonding, page_text, page_language, page_material, \
             start_quest, lock_id, material, sheath, random_property, set_id, max_durability, area_bound, \
             map_bound, bag_family FROM item_template"
        );
        let templates = c
            .query::<Row, _>(sql)
            .map_err(e)?
            .into_iter()
            .map(|mut r| {
                let mut t = ItemTemplate {
                    entry: col(&mut r, 0),
                    class: col(&mut r, 1),
                    subclass: col(&mut r, 2),
                    name: col(&mut r, 3),
                    description: col(&mut r, 4),
                    display_id: col(&mut r, 5),
                    quality: col(&mut r, 6),
                    flags: col(&mut r, 7),
                    buy_price: col(&mut r, 8),
                    sell_price: col(&mut r, 9),
                    inventory_type: col(&mut r, 10),
                    allowable_class: col(&mut r, 11),
                    allowable_race: col(&mut r, 12),
                    item_level: col(&mut r, 13),
                    required_level: col(&mut r, 14),
                    required_skill: col(&mut r, 15),
                    required_skill_rank: col(&mut r, 16),
                    required_spell: col(&mut r, 17),
                    required_honor_rank: col(&mut r, 18),
                    required_city_rank: col(&mut r, 19),
                    required_reputation_faction: col(&mut r, 20),
                    required_reputation_rank: col(&mut r, 21),
                    max_count: col(&mut r, 22),
                    stackable: col(&mut r, 23),
                    container_slots: col(&mut r, 24),
                    ..ItemTemplate::default()
                };
                let mut i = 25;
                for s in &mut t.stats {
                    *s = (col(&mut r, i), col(&mut r, i + 1));
                    i += 2;
                }
                t.delay = col(&mut r, i);
                t.range_mod = col(&mut r, i + 1);
                t.ammo_type = col(&mut r, i + 2);
                i += 3;
                for d in &mut t.damage {
                    *d = (col(&mut r, i), col(&mut r, i + 1), col(&mut r, i + 2));
                    i += 3;
                }
                t.block = col(&mut r, i);
                i += 1;
                for res in &mut t.resistances {
                    *res = col(&mut r, i);
                    i += 1;
                }
                for s in &mut t.spells {
                    *s = ItemSpell {
                        id: col(&mut r, i),
                        trigger: col(&mut r, i + 1),
                        charges: col(&mut r, i + 2),
                        cooldown: col(&mut r, i + 3),
                        category: col(&mut r, i + 4),
                        category_cooldown: col(&mut r, i + 5),
                    };
                    i += 6;
                }
                t.bonding = col(&mut r, i);
                t.page_text = col(&mut r, i + 1);
                t.page_language = col(&mut r, i + 2);
                t.page_material = col(&mut r, i + 3);
                t.start_quest = col(&mut r, i + 4);
                t.lock_id = col(&mut r, i + 5);
                t.material = col(&mut r, i + 6);
                t.sheath = col(&mut r, i + 7);
                t.random_property = col(&mut r, i + 8);
                t.set_id = col(&mut r, i + 9);
                t.max_durability = col(&mut r, i + 10);
                t.area = col(&mut r, i + 11);
                t.map = col(&mut r, i + 12);
                t.bag_family = col(&mut r, i + 13);
                // LoadItemPrototypes corrections that reach the query answer.
                if t.required_reputation_faction != 0
                    && !factions.contains(&t.required_reputation_faction)
                {
                    t.required_reputation_faction = 0;
                }
                // Stack size 0 means 1, more than 255 is cut to 255 (unsigned compare).
                t.stackable = match t.stackable as u32 {
                    0 => 1,
                    n if n > 255 => 255,
                    n => n as i32,
                };
                (t.entry, t)
            })
            .collect();
        Ok(Self { templates, spells })
    }

    /** @brief SMSG_ITEM_QUERY_SINGLE_RESPONSE, or the entry with the high bit set for an unknown item. */
    pub fn query_response(&self, entry: u32) -> Packet {
        let mut w = Writer::new();
        let Some(t) = self.templates.get(&entry) else {
            w.u32(entry | 0x8000_0000);
            return Packet::new(SMSG_ITEM_QUERY_SINGLE_RESPONSE, w.into_bytes());
        };
        let subclass = if t.class == ITEM_CLASS_CONSUMABLE {
            0
        } else {
            t.subclass
        };
        w.u32(t.entry)
            .u32(t.class)
            .u32(subclass)
            .cstring(&t.name)
            .u8(0)
            .u8(0)
            .u8(0)
            .u32(t.display_id)
            .u32(t.quality)
            .u32(t.flags)
            .u32(t.buy_price)
            .u32(t.sell_price)
            .u32(t.inventory_type)
            .u32(t.allowable_class as u32)
            .u32(t.allowable_race as u32)
            .u32(t.item_level)
            .u32(t.required_level)
            .u32(t.required_skill)
            .u32(t.required_skill_rank)
            .u32(t.required_spell)
            // Items with a spell in their first slot ("insignia style") send no honor rank.
            .u32(if t.spells[0].id != 0 {
                0
            } else {
                t.required_honor_rank
            })
            .u32(t.required_city_rank)
            .u32(t.required_reputation_faction)
            .u32(if t.required_reputation_faction > 0 {
                t.required_reputation_rank
            } else {
                0
            })
            .u32(t.max_count as u32)
            .u32(t.stackable as u32)
            .u32(t.container_slots);
        for (kind, value) in t.stats {
            w.u32(kind).u32(value as u32);
        }
        for (min, max, kind) in t.damage {
            w.f32(min).f32(max).u32(kind);
        }
        for r in t.resistances {
            w.u32(r as u32);
        }
        w.u32(t.delay).u32(t.ammo_type).f32(t.range_mod);
        for s in t.spells {
            match self.spells.get(&s.id) {
                Some(&(recovery, category, category_recovery)) => {
                    w.u32(s.id).u32(s.trigger).u32(s.charges as u32);
                    if s.cooldown >= 0 || s.category_cooldown >= 0 {
                        w.u32(s.cooldown as u32)
                            .u32(s.category)
                            .u32(s.category_cooldown as u32);
                    } else {
                        w.u32(recovery).u32(category).u32(category_recovery);
                    }
                }
                None => {
                    w.u32(0).u32(0).u32(0).u32(u32::MAX).u32(0).u32(u32::MAX);
                }
            }
        }
        w.u32(t.bonding)
            .cstring(&t.description)
            .u32(t.page_text)
            .u32(t.page_language)
            .u32(t.page_material)
            .u32(t.start_quest)
            .u32(t.lock_id)
            .u32(t.material as u32)
            .u32(t.sheath)
            .u32(t.random_property)
            .u32(t.block)
            .u32(t.set_id)
            .u32(t.max_durability)
            .u32(t.area)
            .u32(t.map)
            .u32(t.bag_family);
        Packet::new(SMSG_ITEM_QUERY_SINGLE_RESPONSE, w.into_bytes())
    }
}

impl tw_game::inventory::ItemProtos for ItemData {
    fn exists(&self, entry: u32) -> bool {
        self.templates.contains_key(&entry)
    }
    fn max_durability(&self, entry: u32) -> u32 {
        self.templates.get(&entry).map_or(0, |t| t.max_durability)
    }
    fn container_slots(&self, entry: u32) -> u32 {
        self.templates.get(&entry).map_or(0, |t| t.container_slots)
    }
    fn sell_price(&self, entry: u32) -> u32 {
        self.templates.get(&entry).map_or(0, |t| t.sell_price)
    }
    fn flags(&self, entry: u32) -> u32 {
        self.templates.get(&entry).map_or(0, |t| t.flags)
    }
    fn is_bag(&self, entry: u32) -> bool {
        // INVTYPE_BAG (quivers included).
        self.templates.get(&entry).is_some_and(|t| t.inventory_type == 18)
    }
}
