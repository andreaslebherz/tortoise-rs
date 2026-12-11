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
use tw_game::stats::{EquippedItem, FieldStore, PlayerStats};
use tw_kernel::fields::Fields;
use crate::player::{PlayerRow, load_row};

/** @brief `SPELL_ID_PASSIVE_BATTLE_STANCE`. */
const PASSIVE_BATTLE_STANCE: u32 = 2457;
const CLASS_WARRIOR: u8 = 1;

/** @brief Static data the load needs. */
pub struct LoginData<'a> {
    pub game: &'a GameData,
    pub player: &'a crate::player::PlayerData,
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
    pub stats: PlayerStats,
    /** @brief Every update field as `Player::LoadFromDB` leaves them. */
    pub fields: Fields,
}

/** @brief `tw-kernel` fields as the stat code's field store. */
struct Fs<'a>(&'a mut Fields);

impl FieldStore for Fs<'_> {
    fn get(&self, index: u16) -> u32 {
        self.0.get(index)
    }
    fn set(&mut self, index: u16, value: u32) {
        self.0.set(index, value);
    }
}

/** @brief Feeds pending aura events to the stat code, with the spell book's skills and the effect flags. */
fn drain(d: &LoginData, book: &SpellBook, auras: &mut UnitAuras, stats: &mut PlayerStats, fields: &mut Fields) {
    for (&skill, &(pos, st)) in &book.skill_status {
        if st == tw_game::spellbook::SKILL_DELETED {
            stats.skills.remove(&skill);
            continue;
        }
        let slot = book.skills[pos];
        stats.skills.insert(skill, (slot.value as u16, (slot.value >> 16) as u16, slot.bonus));
    }
    stats.can_parry |= auras.can_parry;
    stats.can_block |= auras.can_block;
    stats.can_dual_wield |= auras.can_dual_wield;
    let events = std::mem::take(&mut auras.events);
    let mut fs = Fs(fields);
    for ev in &events {
        stats.handle_aura(&mut fs, &d.game.spells, ev);
    }
}

impl LoadedPlayer {
    /** @brief Loads a character; `now` is the wall clock the C++ compares logout time with. */
    pub fn load(d: &LoginData, chars: &Pool, c: &mut PooledConn, guid: u32, now: i64) -> Result<Self, String> {
        let e = |e: tw_db::mysql::Error| e.to_string();
        let row = load_row(chars, guid).map_err(e)?.ok_or("no such character")?;
        let (extra, logout, rest_text, resting): (u32, i64, Option<String>, i32) = c
            .exec_first(
                "SELECT extraBonusTalentCount, logout_time, CAST(rest_bonus AS CHAR), is_logout_resting FROM characters \
                 WHERE guid = ?",
                (guid,),
            )
            .map_err(e)?
            .ok_or("no such character")?;
        // Field::GetFloat: atof of the text, then float.
        let rest_bonus = rest_text.and_then(|t| t.trim().parse::<f64>().ok()).unwrap_or(0.0) as f32;
        let book_data = d.game.book();
        let mut fields = crate::player::build_fields(&row, d.player);
        let mut stats = PlayerStats::new(row.class, u32::from(row.level));
        {
            let level = u32::from(row.level);
            let lstats = d.game.level_stats.get(&(row.race, row.class, level)).copied().unwrap_or([0; 5]);
            let (hp, mana) = d.game.class_level_stats.get(&(row.class, level)).copied().unwrap_or((0, 0));
            let xp = d.player.xp_for_level(level);
            let power = u32::from(d.player.class_power_type(row.class));
            stats.init_for_level(&mut Fs(&mut fields), lstats, hp, mana, xp, power);
        }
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
        drain(d, &book, &mut auras, &mut stats, &mut fields);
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
        drain(d, &book, &mut auras, &mut stats, &mut fields);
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
        drain(d, &book, &mut auras, &mut stats, &mut fields);
        // _LoadSpells .. _LoadQuestStatus learn in the current form; their casts follow in order.
        book.form = auras.form;
        book.aura_state = auras.aura_state;
        let saved = SpellBook::saved_spells(c, guid)?;
        book.load_spells_phase(&book_data, &saved);
        // Rest bonus: saved value plus offline rest (time since logout as the C++ uint32 difference).
        {
            let time_diff = (now - logout) as u32;
            if time_diff > 0 {
                let xp = d.player.xp_for_level(u32::from(row.level)) as f32;
                // Rate.Rest.Offline.InTavernOrCity and .InWilderness are 1 (mangosd.conf).
                let mut bonus = time_diff as f32 * (xp / 1_152_000.0);
                bonus *= if resting > 0 { 1.0 } else { 1.0 / 4.0 };
                set_rest_bonus(&mut fields, u32::from(row.level), rest_bonus + bonus);
            }
        }
        let quest_log = QuestLog::load(c, guid, d.quests)?;
        for &s in &quest_log.rewarded_spells {
            book.learn_quest_rewarded_spell(&book_data, s);
        }
        auras.known_spells = book.known_spells();
        replay(&ad, &mut auras, &book.casts[book.skill_casts..]);
        drain(d, &book, &mut auras, &mut stats, &mut fields);
        apply_item_phase(d, &ad, &book, &inventory, &mut auras, &mut stats, &mut fields);
        if !auras.alive {
            auras.remove_all_on_death(&ad);
        }
        drain(d, &book, &mut auras, &mut stats, &mut fields);

        // Remaining field groups: spell book, items, quest log, auras.
        crate::player::apply_book(&mut fields, &book);
        for (k, slot) in book.skills.iter().enumerate() {
            if slot.index != 0 {
                let skill = slot.index & 0xFFFF;
                fields.set(tw_proto::update_fields::unit::PLAYER_SKILL_INFO_1_1 + 3 * k as u16 + 2, stats.skill_bonus_word(skill));
            }
        }
        crate::player::apply_inventory(&mut fields, &inventory);
        crate::player::apply_quest_log(&mut fields, &quest_log);
        apply_aura_fields(&mut fields, &auras);
        {
            use tw_proto::update_fields::unit::*;
            fields.set(UNIT_FIELD_AURASTATE, auras.aura_state);
            // LoadFromDB marks rage and mana users in UNIT_FIELD_BYTES_1 byte 1; the form is byte 2.
            let power = fields.get(UNIT_FIELD_BYTES_0) >> 24;
            let mut b1 = fields.get(UNIT_FIELD_BYTES_1);
            if power == 1 || power == 0 {
                b1 = (b1 & !0xFF00) | 0xEE00;
            }
            b1 = (b1 & !0x00FF_0000) | ((auras.form & 0xFF) << 16);
            fields.set(UNIT_FIELD_BYTES_1, b1);
            // InitStatsForLevel clears AFK, DND, GM, ghost and FFA PvP; the ghost aura sets ghost again.
            // HandleAuraModStun sets the stunned flag; auras removed by standing up sit the player down.
            if auras.holders.iter().any(|h| h.auras.iter().flatten().any(|a| a.aura_type == tw_game::defines::aura::SPELL_AURA_MOD_STUN)) {
                let uf = fields.get(UNIT_FIELD_FLAGS);
                fields.set(UNIT_FIELD_FLAGS, uf | 0x0004_0000);
            }
            if auras.holders.iter().any(|h| d.game.spells.get(h.spell).is_some_and(|s| s.aura_interrupt_flags & 0x0004_0000 != 0)) {
                let b1 = fields.get(UNIT_FIELD_BYTES_1);
                if b1 & 0xFF == 0 {
                    fields.set(UNIT_FIELD_BYTES_1, (b1 & !0xFF) | 1);
                }
            }
            // PvP desired becomes the unit PvP flag (UpdatePvP(true)).
            if fields.get(PLAYER_FLAGS) & 0x200 != 0 {
                let uf = fields.get(UNIT_FIELD_FLAGS);
                fields.set(UNIT_FIELD_FLAGS, uf | 0x1000);
            }
            let mut pf = fields.get(PLAYER_FLAGS) & !(0x2 | 0x4 | 0x8 | 0x10 | 0x80 | 0x200);
            if !auras.alive {
                pf |= 0x10;
            }
            fields.set(PLAYER_FLAGS, pf);
        }
        // Active title (character_titles); earned-title awards on login belong to the title system (M6).
        {
            let titles: Vec<(u8, u8)> =
                c.exec("SELECT title, active FROM character_titles WHERE guid = ?", (guid,)).map_err(e)?;
            let active = titles.iter().filter(|t| t.1 != 0).map(|t| t.0).next_back().unwrap_or(0);
            use tw_proto::update_fields::unit::PLAYER_BYTES_3;
            let b3 = fields.get(PLAYER_BYTES_3);
            fields.set(PLAYER_BYTES_3, (b3 & !0x00FF_0000) | (u32::from(active) << 16));
        }
        // SetCanModifyStats(true); UpdateAllStats(); then the saved health and powers (capped).
        stats.update_all_stats(&mut Fs(&mut fields), &d.game.spells);
        {
            use tw_proto::update_fields::unit::*;
            let max = fields.get(UNIT_FIELD_MAXHEALTH);
            fields.set(UNIT_FIELD_HEALTH, row.health.min(max));
            for p in 0..5u16 {
                let max = fields.get(UNIT_FIELD_MAXPOWER1 + p);
                fields.set(UNIT_FIELD_POWER1 + p, row.power[p as usize].min(max));
            }
        }
        Ok(Self { row, book, quest_log, inventory, auras, stats, fields })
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

/** @brief The stat item view of an inventory item. */
fn equipped(d: &LoginData, item: &tw_game::inventory::ItemInstance) -> Option<EquippedItem> {
    let p = d.items.templates.get(&item.entry)?;
    Some(EquippedItem {
        guid: (0x4000u64 << 48) | u64::from(item.guid),
        entry: item.entry,
        class: p.class,
        subclass: p.subclass,
        inventory_type: p.inventory_type,
        delay: p.delay,
        broken: item.is_broken(p.max_durability),
        ammo_type: p.ammo_type,
        armor: p.resistances[0] as u32,
    })
}

/** @brief `_ApplyAllItemMods`: first weapon-dependent aura mods, item bonuses and ammo for every equipped
 * slot, then item set bonuses, equip spells and enchantments, slot by slot. */
#[allow(clippy::too_many_arguments)]
fn apply_item_phase(
    d: &LoginData,
    ad: &AuraData,
    book: &SpellBook,
    inv: &Inventory,
    auras: &mut UnitAuras,
    stats: &mut PlayerStats,
    fields: &mut Fields,
) {
    use tw_game::stats::{BASE_ATTACK, OFF_ATTACK, RANGED_ATTACK};
    // The items are in their slots before _ApplyAllItemMods runs.
    stats.weapons = [
        inv.at(15).and_then(|i| equipped(d, i)),
        inv.at(16).and_then(|i| equipped(d, i)),
        inv.at(17).and_then(|i| equipped(d, i)),
    ];
    stats.offhand_item = inv.at(16).and_then(|i| equipped(d, i));
    for slot in 0..tw_game::inventory::INVENTORY_SLOT_BAG_END {
        let Some(item) = inv.at(slot) else { continue };
        let Some(proto) = d.items.templates.get(&item.entry) else { continue };
        let Some(eq) = equipped(d, item) else { continue };
        if eq.broken {
            continue;
        }
        let att = match slot {
            15 => Some(BASE_ATTACK),
            16 => Some(OFF_ATTACK),
            17 => Some(RANGED_ATTACK),
            _ => None,
        };
        let mut fs = Fs(fields);
        if let Some(att) = att {
            stats.apply_weapon_dependent_auras(&mut fs, &d.game.spells, eq, att);
        }
        let ranged = matches!(proto.inventory_type, 15 | 25 | 26);
        let resist: [i32; 6] = std::array::from_fn(|k| proto.resistances[k + 1]);
        stats.apply_item_bonuses(&mut fs, slot, eq, &proto.stats, proto.resistances[0], proto.block, &resist, &proto.damage, ranged);
        if slot == 17 {
            // _ApplyAmmoBonuses
            let ammo = fs.get(tw_proto::update_fields::unit::PLAYER_AMMO_ID);
            if ammo != 0 {
                let dps = d.items.templates.get(&ammo).filter(|a| a.class == 6 && ammo_fits(proto, a)).map_or(0.0, |a| {
                    (a.damage[0].0 + a.damage[0].1) / 2.0
                });
                stats.set_ammo_dps(dps);
            }
        }
    }
    apply_item_auras(d, ad, book, inv, auras, stats, fields);
}

/** @brief `CheckAmmoCompatibility`: arrows for bows and crossbows, bullets for guns. */
fn ammo_fits(weapon: &crate::item::ItemTemplate, ammo: &crate::item::ItemTemplate) -> bool {
    if weapon.class != 2 {
        return false;
    }
    match weapon.subclass {
        2 | 18 => ammo.subclass == 2,
        3 => ammo.subclass == 3,
        _ => false,
    }
}

/** @brief The aura part of `_ApplyAllItemMods`: item set bonuses, equip spells and enchantments of
 * equipped, unbroken items, slot by slot. */
fn apply_item_auras(
    d: &LoginData,
    ad: &AuraData,
    book: &SpellBook,
    inv: &Inventory,
    auras: &mut UnitAuras,
    stats: &mut PlayerStats,
    fields: &mut Fields,
) {
    const ITEM_SPELLTRIGGER_ON_EQUIP: u32 = 1;
    const ENCHANT_EQUIP_SPELL: u32 = 3;
    const ENCHANT_TOTEM: u32 = 6;
    const ENCHANT_DAMAGE: u32 = 2;
    const ENCHANT_RESISTANCE: u32 = 4;
    const ENCHANT_STAT: u32 = 5;
    use tw_game::defines::unit_mods::*;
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
                        drain(d, book, auras, stats, fields);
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
                drain(d, book, auras, stats, fields);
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
                let amount = en.amount[k] as f32;
                match en.kind[k] {
                    ENCHANT_EQUIP_SPELL if spell != 0 => auras.cast_self(ad, spell, guid),
                    ENCHANT_TOTEM if d_class(book) == CLASS_SHAMAN => {
                        if spell != 0 {
                            auras.cast_self(ad, spell, guid);
                        } else if slot == 15 || slot == 16 {
                            let add = en.amount[k] as f32 * proto.delay as f32 / 1000.0;
                            let um = if slot == 15 { UNIT_MOD_DAMAGE_MAINHAND } else { UNIT_MOD_DAMAGE_OFFHAND };
                            stats.handle_stat_modifier(um, 2, add, true);
                        }
                    }
                    ENCHANT_DAMAGE => match slot {
                        15 => stats.handle_stat_modifier(UNIT_MOD_DAMAGE_MAINHAND, 2, amount, true),
                        16 => stats.handle_stat_modifier(UNIT_MOD_DAMAGE_OFFHAND, 2, amount, true),
                        17 => stats.handle_stat_modifier(UNIT_MOD_DAMAGE_RANGED, 2, amount, true),
                        _ => {}
                    },
                    ENCHANT_RESISTANCE => stats.handle_stat_modifier(UNIT_MOD_RESISTANCE_START + spell, 2, amount, true),
                    ENCHANT_STAT => stats.apply_enchant_stat(&mut Fs(fields), spell, amount),
                    _ => {}
                }
                drain(d, book, auras, stats, fields);
            }
        }
    }
}

/** @brief `Player::SetRestBonus` (max level 60, no exhaustion challenge). */
fn set_rest_bonus(f: &mut Fields, level: u32, new: f32) {
    use tw_proto::update_fields::unit::*;
    let mut v = if level >= 60 { 0.0 } else { new };
    if v < 0.0 {
        v = 0.0;
    }
    let max = f.get(PLAYER_NEXT_LEVEL_XP) as f32 * 1.5 / 2.0;
    if v > max {
        v = max;
    }
    let b2 = f.get(PLAYER_BYTES_2);
    if v > 10.0 {
        f.set(PLAYER_BYTES_2, (b2 & 0x00FF_FFFF) | (1 << 24));
    } else if v <= 1.0 {
        f.set(PLAYER_BYTES_2, (b2 & 0x00FF_FFFF) | (2 << 24));
    }
    f.set(PLAYER_REST_STATE_EXPERIENCE, v as u32);
}

/**
 * @brief After a runtime aura change (cast or removal in the world): feeds the aura events to the stat code
 * and rewrites the aura fields and aura state, as the aura handlers do in C++ as they go.
 */
pub fn sync_auras(game: &tw_game::data::GameData, auras: &mut UnitAuras, stats: &mut PlayerStats, fields: &mut Fields) {
    let events = std::mem::take(&mut auras.events);
    let mut fs = Fs(fields);
    for ev in &events {
        stats.handle_aura(&mut fs, &game.spells, ev);
    }
    // In the world `CanModifyStats` is true: C++ HandleStatModifier recomputes the touched stat at once. A full
    // recompute after the batch reaches the same fields.
    if !events.is_empty() {
        stats.update_all_stats(&mut fs, &game.spells);
    }
    apply_aura_fields(fields, auras);
    fields.set(tw_proto::update_fields::unit::UNIT_FIELD_AURASTATE, auras.aura_state);
    // SetShapeshiftForm: the client reads the active stance/form from byte 2.
    let b1 = fields.get(tw_proto::update_fields::unit::UNIT_FIELD_BYTES_1);
    fields.set(tw_proto::update_fields::unit::UNIT_FIELD_BYTES_1, (b1 & !0x00FF_0000) | ((auras.form & 0xFF) << 16));
}

/** @brief Aura update fields: spell per slot, flags, levels, applications. */
fn apply_aura_fields(f: &mut Fields, a: &UnitAuras) {
    use tw_proto::update_fields::unit::*;
    for (i, &v) in a.field_aura.iter().enumerate() {
        f.set(UNIT_FIELD_AURA + i as u16, v);
    }
    for (i, &v) in a.field_flags.iter().enumerate() {
        f.set(UNIT_FIELD_AURAFLAGS + i as u16, v);
    }
    for (i, &v) in a.field_levels.iter().enumerate() {
        f.set(UNIT_FIELD_AURALEVELS + i as u16, v);
    }
    for (i, &v) in a.field_applications.iter().enumerate() {
        f.set(UNIT_FIELD_AURAAPPLICATIONS + i as u16, v);
    }
    if a.flag_auras_visible {
        let flags = f.get(UNIT_FIELD_FLAGS);
        f.set(UNIT_FIELD_FLAGS, flags | 0x0800_0000);
    }
}

/** @brief The player's class. */
fn d_class(book: &SpellBook) -> u8 {
    book.class
}

/** @brief The oracle's virtual clock, the `now` of oracle runs. */
pub const ORACLE_NOW: i64 = ORACLE_EPOCH;
