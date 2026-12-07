/*!
 * @brief A player as `Player::LoadFromDB` leaves it, built from the character database: row, spell book,
 * quest log, inventory, auras, in the C++ load order. Shared by the server and the parity tools.
 */

use std::collections::HashMap;

use tw_db::mysql::prelude::Queryable;
use tw_db::mysql::{Pool, PooledConn};
use tw_game::aura::{AuraData, UnitAuras};
use tw_game::data::GameData;
use tw_game::inventory::{Inventory, ORACLE_EPOCH};
use tw_game::quest_log::{QuestInfo, QuestLog};
use tw_game::spellbook::SpellBook;

use crate::item::ItemData;
use crate::player::{PlayerRow, load_row};

/** @brief `SPELL_ID_PASSIVE_BATTLE_STANCE`. */
const PASSIVE_BATTLE_STANCE: u32 = 2457;
const CLASS_WARRIOR: u8 = 1;

/** @brief Static data the load needs. */
pub struct LoginData<'a> {
    pub game: &'a GameData,
    pub items: &'a ItemData,
    pub quests: &'a HashMap<u32, QuestInfo>,
}

/** @brief The loaded player. */
pub struct LoadedPlayer {
    pub row: PlayerRow,
    pub book: SpellBook,
    pub quest_log: QuestLog,
    pub inventory: Inventory,
    pub auras: UnitAuras,
}

impl LoadedPlayer {
    /** @brief Loads a character; `now` is the wall clock the C++ compares logout time with. */
    pub fn load(d: &LoginData, chars: &Pool, c: &mut PooledConn, guid: u32, now: i64) -> Result<Self, String> {
        let e = |e: tw_db::mysql::Error| e.to_string();
        let row = load_row(chars, guid).map_err(e)?.ok_or("no such character")?;
        let (extra, logout): (u32, i64) = c
            .exec_first("SELECT extraBonusTalentCount, logout_time FROM characters WHERE guid = ?", (guid,))
            .map_err(e)?
            .ok_or("no such character")?;
        let book_data = d.game.book();
        let mut book =
            SpellBook::load_skills_from_db(&book_data, c, guid, row.race, row.class, u32::from(row.level), extra)?;
        let inventory = Inventory::load(c, guid, d.items, (now - logout) as u32)?;

        let ad = AuraData { spells: &d.game.spells, maps: &d.game.maps, rules: &d.game.rules };
        let mut auras = UnitAuras::new(u64::from(guid), u32::from(row.level), true);
        // ChrClasses power type; rage for warriors (forms change it later).
        auras.power_type = match row.class {
            1 => tw_game::defines::powers::POWER_RAGE,
            4 => tw_game::defines::powers::POWER_ENERGY,
            _ => tw_game::defines::powers::POWER_MANA,
        };
        auras.class_is_druid = row.class == 11;
        auras.known_spells = book.known_spells();
        replay(&ad, &mut auras, &book.casts[..book.skill_casts]);
        // _LoadAuras clears every aura field first; holders keep their slots.
        auras.field_aura = [0; tw_game::aura::MAX_AURAS];
        auras.field_flags = [0; 6];
        auras.field_levels = [0; 12];
        auras.field_applications = [0; 12];
        type SavedRow = (u64, u32, u32, u32, u32, i32, i32, i32, u32, u32, u32, i32);
        let rows: Vec<(SavedRow, (i32, u32))> = c
            .exec_map(
                "SELECT caster_guid, item_guid, spell, stackcount, remaincharges, basepoints0, basepoints1, \
                 basepoints2, periodictime0, periodictime1, periodictime2, maxduration, remaintime, effIndexMask \
                 FROM character_aura WHERE guid = ?",
                (guid,),
                |r: tw_db::mysql::Row| {
                    let g = |i: usize| -> i64 { r.get_opt::<i64, _>(i).and_then(Result::ok).unwrap_or(0) };
                    let caster: u64 = r.get_opt::<u64, _>(0).and_then(Result::ok).unwrap_or(0);
                    (
                        (
                            caster,
                            g(1) as u32,
                            g(2) as u32,
                            g(3) as u32,
                            g(4) as u32,
                            g(5) as i32,
                            g(6) as i32,
                            g(7) as i32,
                            g(8) as u32,
                            g(9) as u32,
                            g(10) as u32,
                            g(11) as i32,
                        ),
                        (g(12) as i32, g(13) as u32),
                    )
                },
            )
            .map_err(e)?;
        for ((caster, item, spell, stack, charges, b0, b1, b2, p0, p1, p2, maxd), (remain, mask)) in rows {
            auras.load_saved(
                &ad,
                spell,
                caster,
                item,
                stack,
                charges,
                [b0, b1, b2],
                [p0, p1, p2],
                maxd,
                remain,
                mask,
                (now - logout) as u32,
            );
        }
        // Ghost flag comes back with the ghost aura; the player counts as dead from here on.
        auras.alive = !auras.holders.iter().any(|h| {
            h.auras.iter().flatten().any(|a| a.aura_type == tw_game::defines::aura::SPELL_AURA_GHOST)
        });
        if row.class == CLASS_WARRIOR
            && !auras.holders.iter().any(|h| {
                h.auras.iter().flatten().any(|a| a.aura_type == tw_game::defines::aura::SPELL_AURA_MOD_SHAPESHIFT)
            })
        {
            auras.cast_self(&ad, PASSIVE_BATTLE_STANCE, 0);
        }
        // _LoadSpells .. _LoadQuestStatus learn in the current form; their casts follow in order.
        book.form = auras.form;
        let saved = SpellBook::saved_spells(c, guid)?;
        book.load_spells_phase(&book_data, &saved);
        let quest_log = QuestLog::load(c, guid, d.quests)?;
        for &s in &quest_log.rewarded_spells {
            book.learn_quest_rewarded_spell(&book_data, s);
        }
        auras.known_spells = book.known_spells();
        replay(&ad, &mut auras, &book.casts[book.skill_casts..]);
        apply_item_auras(d, &ad, &book, &inventory, &mut auras);
        if !auras.alive {
            auras.remove_all_on_death(&ad);
        }
        Ok(Self { row, book, quest_log, inventory, auras })
    }

    /** @brief Holders in the C++ `OracleDump` "A" line format. */
    pub fn aura_lines(&self) -> Vec<String> {
        self.auras
            .holders
            .iter()
            .map(|h| {
                let mut l = format!(
                    "A {} {} {} {} {} {} {} {}",
                    h.spell,
                    guid_counter(h.caster),
                    h.cast_item & 0xFFFF_FFFF,
                    h.stack,
                    h.slot,
                    h.duration,
                    h.max_duration,
                    u8::from(h.passive)
                );
                for a in h.auras.iter().flatten() {
                    l += &format!(" | {} {} {} {} {}", a.eff, a.aura_type, a.amount, a.misc, a.periodic);
                }
                l
            })
            .collect()
    }
}

/** @brief Replays spell book aura changes in order. */
fn replay(ad: &AuraData, auras: &mut UnitAuras, ops: &[tw_game::spellbook::AuraOp]) {
    for op in ops {
        match *op {
            tw_game::spellbook::AuraOp::Cast(s) => auras.cast_self(ad, s, 0),
            tw_game::spellbook::AuraOp::Remove(s) => auras.remove_spell(ad, s),
        }
    }
}

/** @brief `ObjectGuid::GetCounter`: 24 bits for GUIDs that carry an entry (creatures, pets, objects,
 * transports), 32 for the others (players, items, corpses, dynamic objects, map transports). */
pub fn guid_counter(guid: u64) -> u32 {
    let high = (guid >> 48) as u32;
    let has_entry = !matches!(high, 0x0000 | 0x4000 | 0xF100 | 0xF101 | 0x1FC0);
    if has_entry { (guid & 0x00FF_FFFF) as u32 } else { guid as u32 }
}

/** @brief Current shapeshift form: the misc value of a MOD_SHAPESHIFT aura (UNIT_FIELD_BYTES_2 byte 3). */
fn shapeshift_form(auras: &UnitAuras) -> u32 {
    auras
        .holders
        .iter()
        .flat_map(|h| h.auras.iter().flatten())
        .filter(|a| a.aura_type == tw_game::defines::aura::SPELL_AURA_MOD_SHAPESHIFT)
        .map(|a| a.misc as u32)
        .next_back()
        .unwrap_or(0)
}

/** @brief `SpellEntry::GetErrorAtShapeshiftedCast` == SPELL_CAST_OK. */
fn castable_in_form(d: &LoginData, s: &tw_game::spell::SpellEntry, form: u32) -> bool {
    use tw_game::defines::attr::SPELL_ATTR_NOT_SHAPESHIFT;
    use tw_game::defines::attr_ex2::SPELL_ATTR_EX2_NOT_NEED_SHAPESHIFT;
    use tw_game::defines::effect::SPELL_EFFECT_LEARN_SPELL;
    if d.game.maps.talent_cost(s.id) > 0 && s.effect.contains(&SPELL_EFFECT_LEARN_SPELL) {
        return true;
    }
    let stance = if form != 0 { 1u32 << (form - 1) } else { 0 };
    if stance & s.stances_not != 0 {
        return false;
    }
    if stance & s.stances != 0 {
        return true;
    }
    let shifted = form > 0 && d.game.shapeshift_flags.get(&form).is_some_and(|f| f & 1 == 0);
    if shifted {
        s.attributes & SPELL_ATTR_NOT_SHAPESHIFT == 0 && s.stances == 0
    } else {
        s.attributes_ex2 & SPELL_ATTR_EX2_NOT_NEED_SHAPESHIFT != 0 || s.stances == 0
    }
}

/** @brief The aura part of `_ApplyAllItemMods`: item set bonuses, equip spells and enchantment spells of
 * equipped, unbroken items, slot by slot. */
fn apply_item_auras(d: &LoginData, ad: &AuraData, book: &SpellBook, inv: &Inventory, auras: &mut UnitAuras) {
    const ITEM_SPELLTRIGGER_ON_EQUIP: u32 = 1;
    const ENCHANT_EQUIP_SPELL: u32 = 3;
    const ENCHANT_TOTEM: u32 = 6;
    const CLASS_SHAMAN: u8 = 7;
    // m_ItemSetEff: set id, item count, spells applied.
    let mut sets: Vec<(u32, u32, Vec<u32>)> = Vec::new();
    for slot in 0..tw_game::inventory::INVENTORY_SLOT_BAG_END {
        let Some(item) = inv.at(slot) else { continue };
        let Some(proto) = d.items.templates.get(&item.entry) else { continue };
        let guid = (0x4000u64 << 48) | u64::from(item.guid);
        if proto.set_id != 0
            && let Some(set) = d.game.item_sets.get(&proto.set_id)
        {
            let skill_ok = set.required_skill == 0
                || u32::from(book.skill_value_pure(set.required_skill)) >= set.required_skill_value;
            if skill_ok {
                let idx = match sets.iter().position(|e| e.0 == proto.set_id) {
                    Some(i) => i,
                    None => {
                        sets.push((proto.set_id, 0, Vec::new()));
                        sets.len() - 1
                    }
                };
                sets[idx].1 += 1;
                for x in 0..8 {
                    let spell = set.spells[x];
                    if spell == 0 || set.thresholds[x] > sets[idx].1 || sets[idx].2.contains(&spell) {
                        continue;
                    }
                    if sets[idx].2.len() >= 8 {
                        break;
                    }
                    let Some(s) = d.game.spells.get(spell) else { break };
                    sets[idx].2.push(spell);
                    if castable_in_form(d, s, shapeshift_form(auras)) {
                        auras.cast_self(ad, spell, 0);
                    }
                }
            }
        }
        if item.is_broken(proto.max_durability) {
            continue;
        }
        for sp in &proto.spells {
            if sp.id == 0 || sp.trigger != ITEM_SPELLTRIGGER_ON_EQUIP {
                continue;
            }
            let Some(s) = d.game.spells.get(sp.id) else { continue };
            if castable_in_form(d, s, shapeshift_form(auras)) {
                auras.cast_self(ad, sp.id, guid);
            }
        }
        if slot >= tw_game::inventory::EQUIPMENT_SLOT_END {
            continue;
        }
        for e in 0..7 {
            let id = item.enchantment_id(e);
            let Some(en) = d.game.enchantments.get(&id) else { continue };
            for k in 0..3 {
                let spell = en.spell[k];
                match en.kind[k] {
                    ENCHANT_EQUIP_SPELL if spell != 0 => auras.cast_self(ad, spell, guid),
                    ENCHANT_TOTEM if spell != 0 && d_class(book) == CLASS_SHAMAN => auras.cast_self(ad, spell, guid),
                    _ => {}
                }
            }
        }
    }
}

/** @brief The player's class. */
fn d_class(book: &SpellBook) -> u8 {
    book.class
}

/** @brief The oracle's virtual clock, the `now` of oracle runs. */
pub const ORACLE_NOW: i64 = ORACLE_EPOCH;
