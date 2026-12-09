/*!
 * @brief The player's items as world objects (start of M6): item and bag create blocks for the owner at
 * login (`Player::BuildCreateUpdateBlockForPlayer`), and taking items out of a corpse's loot
 * (`HandleAutostoreLootItemOpcode`: `CanStoreNewItem` into partial stacks, then free backpack slots, then
 * bags; `StoreNewItem`; SMSG_LOOT_REMOVED, SMSG_ITEM_PUSH_RESULT). Items are written to the database at once.
 * Not yet: equipping, moving, splitting, destroying, selling, special bags, unique counts, random
 * property enchantments of new items.
 */

use std::collections::HashMap;

use tw_db::mysql::prelude::Queryable;
use tw_game::inventory::{
    INVENTORY_SLOT_BAG_END, INVENTORY_SLOT_BAG_START, INVENTORY_SLOT_ITEM_END, ITEM_GUID_HIGH, Inventory, ItemInstance,
};
use tw_kernel::fields::{Fields, NoRewrite, Viewer, type_id};
use tw_proto::update_block::{Block, MovementBlock};
use tw_proto::update_fields::{container, item as itf, object};
use tw_proto::update_fields::unit::PLAYER_FIELD_INV_SLOT_HEAD;
use tw_world::loot::Looter;

use super::*;

/** @brief `INVENTORY_SLOT_ITEM_START`. */
const INVENTORY_SLOT_ITEM_START: u8 = 23;
/** @brief `INVENTORY_SLOT_BAG_0`: the backpack in item push results. */
const INVENTORY_SLOT_BAG_0: u8 = 255;
const EQUIP_ERR_ALREADY_LOOTED: u8 = 49;
const EQUIP_ERR_INVENTORY_FULL: u8 = 50;
/** @brief `ITEM_DYNFLAG_BINDED`. */
const ITEM_DYNFLAG_BINDED: u32 = 0x1;
const BIND_WHEN_PICKED_UP: u32 = 1;
const BIND_QUEST_ITEM: u32 = 4;
/** @brief `ITEM_CLASS_CONTAINER` with subclass 0: a plain bag anything fits into. */
const ITEM_CLASS_CONTAINER: u32 = 1;

/** @brief The owner's view of its items: fields per item low GUID. */
#[derive(Clone, Debug, Default)]
pub struct ItemObjects {
    pub fields: HashMap<u32, Fields>,
}

/** @brief Item (or bag) fields as `Item::LoadFromDB` / `Bag::LoadFromDB` set them. */
fn item_fields(it: &ItemInstance, owner: u64, contained: u64, t: Option<&tw_world::item::ItemTemplate>, bag: Option<&[(u8, u32)]>) -> Fields {
    let is_bag = bag.is_some();
    let mut f = Fields::new(if is_bag { type_id::CONTAINER } else { type_id::ITEM });
    f.set(object::OBJECT_FIELD_GUID, it.guid);
    f.set(object::OBJECT_FIELD_GUID + 1, ITEM_GUID_HIGH);
    f.set(object::OBJECT_FIELD_TYPE, if is_bag { 7 } else { 3 });
    f.set(object::OBJECT_FIELD_ENTRY, it.entry);
    f.set_f32(object::OBJECT_FIELD_SCALE_X, 1.0);
    f.set(itf::ITEM_FIELD_OWNER, owner as u32);
    f.set(itf::ITEM_FIELD_OWNER + 1, (owner >> 32) as u32);
    f.set(itf::ITEM_FIELD_CONTAINED, contained as u32);
    f.set(itf::ITEM_FIELD_CONTAINED + 1, (contained >> 32) as u32);
    f.set(itf::ITEM_FIELD_CREATOR, it.creator);
    f.set(itf::ITEM_FIELD_GIFTCREATOR, it.gift_creator);
    f.set(itf::ITEM_FIELD_STACK_COUNT, it.count);
    f.set(itf::ITEM_FIELD_DURATION, it.duration);
    for (i, &c) in it.charges.iter().enumerate() {
        f.set(itf::ITEM_FIELD_SPELL_CHARGES + i as u16, c as u32);
    }
    f.set(itf::ITEM_FIELD_FLAGS, it.flags);
    for (i, &e) in it.enchantments.iter().enumerate() {
        f.set(itf::ITEM_FIELD_ENCHANTMENT + i as u16, e);
    }
    f.set(itf::ITEM_FIELD_RANDOM_PROPERTIES_ID, it.random_property_id as u32);
    f.set(itf::ITEM_FIELD_ITEM_TEXT_ID, it.text);
    f.set(itf::ITEM_FIELD_DURABILITY, it.durability);
    f.set(itf::ITEM_FIELD_MAXDURABILITY, t.map_or(0, |t| t.max_durability));
    if let Some(slots) = bag {
        f.set(container::CONTAINER_FIELD_NUM_SLOTS, t.map_or(0, |t| t.container_slots));
        for &(slot, guid) in slots {
            f.set(container::CONTAINER_FIELD_SLOT_1 + 2 * u16::from(slot), guid);
            f.set(container::CONTAINER_FIELD_SLOT_1 + 2 * u16::from(slot) + 1, ITEM_GUID_HIGH);
        }
    }
    f
}

/** @brief A create block of an item for its owner (UPDATEFLAG_ALL). */
fn create_block(f: &Fields, new_object: bool) -> Vec<u8> {
    use tw_proto::update::{flag, kind};
    let guid = u64::from(f.get(object::OBJECT_FIELD_GUID)) | (u64::from(ITEM_GUID_HIGH) << 32);
    let block = Block::Create {
        kind: if new_object { kind::CREATE_OBJECT2 } else { kind::CREATE_OBJECT },
        guid,
        type_id: f.type_id(),
        movement: MovementBlock {
            flags: flag::ALL,
            living: None,
            position: None,
            high_guid: 0,
            all: 1,
            victim: 0,
            transport_time: 0,
        },
        values: f.create_values(Viewer { is_self: true, game_master: false }, false, &NoRewrite),
    };
    let mut w = Writer::new();
    block.write(&mut w);
    w.into_bytes()
}

/** @brief Item GUID as the client sees it. */
fn full_guid(low: u32) -> u64 {
    u64::from(low) | (u64::from(ITEM_GUID_HIGH) << 32)
}

/** @brief SMSG_INVENTORY_CHANGE_FAILURE without items. */
fn equip_error(msg: u8) -> Packet {
    let mut w = Writer::new();
    w.u8(msg).u64(0).u64(0).u8(0);
    Packet::new(op::SMSG_INVENTORY_CHANGE_FAILURE, w.into_bytes())
}

/** @brief Builds the item objects of a loaded inventory and their create blocks in the C++ order
 * (equipment, bags with their contents, backpack, bank, buyback, keyring). */
pub(super) fn login_items(inv: &Inventory, owner: u64, items: &tw_world::item::ItemData) -> (ItemObjects, Vec<Vec<u8>>) {
    let mut objs = ItemObjects::default();
    let mut blocks = Vec::new();
    for slot in 0..tw_game::inventory::KEYRING_SLOT_END {
        let Some(it) = inv.at(slot) else { continue };
        let t = items.templates.get(&it.entry);
        let contents: Vec<(u8, u32)> =
            inv.in_bags.iter().filter(|(b, _, _)| *b == slot).map(|(_, s, i)| (*s, i.guid)).collect();
        let is_bag = items.templates.get(&it.entry).is_some_and(|t| t.inventory_type == 18)
            && ((INVENTORY_SLOT_BAG_START..INVENTORY_SLOT_BAG_END).contains(&slot) || (63..69).contains(&slot));
        let f = item_fields(it, owner, owner, t, is_bag.then_some(&contents[..]));
        blocks.push(create_block(&f, false));
        objs.fields.insert(it.guid, f);
        if is_bag {
            for (_, s, inner) in inv.in_bags.iter().filter(|(b, _, _)| *b == slot) {
                let _ = s;
                let f = item_fields(inner, owner, full_guid(it.guid), items.templates.get(&inner.entry), None);
                blocks.push(create_block(&f, false));
                objs.fields.insert(inner.guid, f);
            }
        }
    }
    (objs, blocks)
}

/** @brief A solo looter (quests come with M6). */
struct Solo(u32);

impl Looter for Solo {
    fn guid_low(&self) -> u32 {
        self.0
    }
    fn has_quest_for_item(&self, _item: u32) -> bool {
        false
    }
    fn knows_quest(&self, _quest: u32) -> bool {
        false
    }
}

/** @brief Where a new item goes: a stack to grow (item guid, amount) or a free slot (bag slot or 0, slot). */
enum Dest {
    Merge(u32, u32),
    Free(u8, u8),
}

impl World {
    /** @brief `CanStoreNewItem(NULL_BAG, NULL_SLOT)` for a plain item: partial stacks in the backpack, then
     * in bags; then a free backpack slot, then a free slot in a plain bag. */
    fn find_store(&self, inv: &Inventory, entry: u32, mut count: u32) -> Option<Vec<Dest>> {
        let t = self.items.templates.get(&entry)?;
        let max_stack = t.stackable.max(1) as u32;
        let mut out = Vec::new();
        if max_stack > 1 {
            let mut stacks: Vec<(u32, u32)> = Vec::new();
            for slot in INVENTORY_SLOT_ITEM_START..INVENTORY_SLOT_ITEM_END {
                if let Some(it) = inv.at(slot).filter(|it| it.entry == entry && it.count < max_stack) {
                    stacks.push((it.guid, it.count));
                }
            }
            for bag in INVENTORY_SLOT_BAG_START..INVENTORY_SLOT_BAG_END {
                for (_, _, it) in inv.in_bags.iter().filter(|(b, _, it)| *b == bag && it.entry == entry && it.count < max_stack) {
                    stacks.push((it.guid, it.count));
                }
            }
            for (guid, have) in stacks {
                let take = (max_stack - have).min(count);
                out.push(Dest::Merge(guid, take));
                count -= take;
                if count == 0 {
                    return Some(out);
                }
            }
        }
        let mut free: Vec<(u8, u8)> = (INVENTORY_SLOT_ITEM_START..INVENTORY_SLOT_ITEM_END).filter(|&s| inv.at(s).is_none()).map(|s| (0, s)).collect();
        for bag in INVENTORY_SLOT_BAG_START..INVENTORY_SLOT_BAG_END {
            let Some(b) = inv.at(bag) else { continue };
            let Some(bt) = self.items.templates.get(&b.entry) else { continue };
            if bt.class != ITEM_CLASS_CONTAINER || bt.subclass != 0 {
                continue;
            }
            for s in 0..bt.container_slots.min(36) as u8 {
                if !inv.in_bags.iter().any(|(bb, ss, _)| *bb == bag && *ss == s) {
                    free.push((bag, s));
                }
            }
        }
        for (bag, slot) in free {
            if count == 0 {
                break;
            }
            let take = max_stack.min(count);
            out.push(Dest::Free(bag, slot));
            count -= take;
        }
        (count == 0).then_some(out)
    }

    /** @brief CMSG_AUTOSTORE_LOOT_ITEM: one loot slot into the bags. */
    pub(super) fn autostore_loot_item(&mut self, account: u32, body: &[u8]) -> Vec<Packet> {
        let Some(&loot_slot) = body.first() else { return Vec::new() };
        let Some(p) = self.sessions.get(&account).and_then(|s| s.player.as_ref()) else { return Vec::new() };
        let Some(guid) = p.loot_guid else { return Vec::new() };
        let me = p.guid;
        let Some(index) = self.creatures.index_of(guid) else { return Vec::new() };
        let Some(c) = self.creatures.unit(index) else { return Vec::new() };
        if c.died_at.is_none() || c.looter != me {
            return Vec::new();
        }
        let Some(loot) = c.loot.as_ref() else { return Vec::new() };
        // LootItemInSlot for the solo owner: plain items by index (quest and FFA items come with M6).
        let Some(li) = loot.items.get(loot_slot as usize).filter(|i| !i.is_looted && !i.freeforall).cloned() else {
            return vec![equip_error(EQUIP_ERR_ALREADY_LOOTED)];
        };
        if !self.loot_tables.allowed_for_player(&li, &Solo(me as u32), &self.items) {
            return vec![equip_error(EQUIP_ERR_ALREADY_LOOTED)];
        }
        let inv = &self.sessions[&account].player.as_ref().expect("player").inventory;
        let Some(dests) = self.find_store(inv, li.itemid, li.count) else {
            return vec![equip_error(EQUIP_ERR_INVENTORY_FULL)];
        };
        let mut out = self.store_new_item(account, li.itemid, li.count, li.random_property_id, dests);
        // NotifyItemRemoved, then the loot bookkeeping.
        if let Some(l) = self.creatures.unit_mut(index).and_then(|c| c.loot.as_mut()) {
            l.items[loot_slot as usize].is_looted = true;
            l.unlooted_count = l.unlooted_count.saturating_sub(1);
        }
        out.insert(0, Packet::new(op::SMSG_LOOT_REMOVED, vec![loot_slot]));
        out
    }

    /** @brief `StoreNewItem` at the found destinations: stack growth or new items, fields, packets, rows. */
    fn store_new_item(&mut self, account: u32, entry: u32, count: u32, random_property: i32, dests: Vec<Dest>) -> Vec<Packet> {
        let Some(t) = self.items.templates.get(&entry).cloned() else { return Vec::new() };
        let max_stack = t.stackable.max(1) as u32;
        let mut left = count;
        let mut out = Vec::new();
        let mut blocks: Vec<Vec<u8>> = Vec::new();
        let mut rows: Vec<String> = Vec::new();
        let mut push: Option<(u8, u32, u32)> = None; // bag slot, slot (or -1), guid
        let Some(p) = self.sessions.get(&account).and_then(|s| s.player.as_ref()) else { return Vec::new() };
        let owner = p.guid;
        let owner_low = owner as u32;
        for d in dests {
            match d {
                Dest::Merge(guid, take) => {
                    let p = self.player_mut(account).expect("player");
                    let mut new_count = 0;
                    if let Some(it) = p.inventory.slots.iter_mut().flatten().find(|it| it.guid == guid) {
                        it.count += take;
                        new_count = it.count;
                    } else if let Some((_, _, it)) = p.inventory.in_bags.iter_mut().find(|(_, _, it)| it.guid == guid) {
                        it.count += take;
                        new_count = it.count;
                    }
                    if let Some(f) = p.items.fields.get_mut(&guid) {
                        f.set(itf::ITEM_FIELD_STACK_COUNT, new_count);
                        let v = f.update_values(Viewer { is_self: true, game_master: false }, false, &NoRewrite);
                        let mut w = Writer::new();
                        Block::Values { guid: full_guid(guid), values: v }.write(&mut w);
                        blocks.push(w.into_bytes());
                        f.sync_mirror();
                    }
                    rows.push(format!("UPDATE item_instance SET count = {new_count} WHERE guid = {guid}"));
                    let bag_slot = p.inventory.in_bags.iter().find(|(_, _, it)| it.guid == guid).map_or(INVENTORY_SLOT_BAG_0, |(b, _, _)| *b);
                    push.get_or_insert((bag_slot, u32::MAX, guid));
                    left -= take;
                }
                Dest::Free(bag, slot) => {
                    let take = max_stack.min(left);
                    left -= take;
                    self.next_item_guid += 1;
                    let guid = self.next_item_guid;
                    let mut flags = 0;
                    if matches!(t.bonding, BIND_WHEN_PICKED_UP | BIND_QUEST_ITEM) {
                        flags |= ITEM_DYNFLAG_BINDED;
                    }
                    let it = ItemInstance {
                        guid,
                        entry,
                        count: take,
                        flags,
                        random_property_id: random_property,
                        durability: t.max_durability,
                        bag: 0,
                        slot,
                        charges: std::array::from_fn(|i| t.spells[i].charges),
                        ..Default::default()
                    };
                    let p = self.player_mut(account).expect("player");
                    let bag_guid = if bag == 0 { 0 } else { p.inventory.at(bag).map_or(0, |b| b.guid) };
                    let contained = if bag == 0 { owner } else { full_guid(bag_guid) };
                    let f = item_fields(&it, owner, contained, Some(&t), None);
                    blocks.push(create_block(&f, false));
                    let mut f = f;
                    f.sync_mirror();
                    p.items.fields.insert(guid, f);
                    if bag == 0 {
                        p.inventory.slots[slot as usize] = Some(it.clone());
                        p.fields.set(PLAYER_FIELD_INV_SLOT_HEAD + 2 * u16::from(slot), guid);
                        p.fields.set(PLAYER_FIELD_INV_SLOT_HEAD + 2 * u16::from(slot) + 1, ITEM_GUID_HIGH);
                    } else {
                        p.inventory.in_bags.push((bag, slot, it.clone()));
                        if let Some(bf) = p.items.fields.get_mut(&bag_guid) {
                            bf.set(container::CONTAINER_FIELD_SLOT_1 + 2 * u16::from(slot), guid);
                            bf.set(container::CONTAINER_FIELD_SLOT_1 + 2 * u16::from(slot) + 1, ITEM_GUID_HIGH);
                            let v = bf.update_values(Viewer { is_self: true, game_master: false }, false, &NoRewrite);
                            let mut w = Writer::new();
                            Block::Values { guid: full_guid(bag_guid), values: v }.write(&mut w);
                            blocks.push(w.into_bytes());
                            bf.sync_mirror();
                        }
                    }
                    let charges: Vec<String> = it.charges.iter().map(|c| c.to_string()).collect();
                    let enchant = vec!["0"; 21].join(" ");
                    rows.push(format!(
                        "INSERT INTO item_instance (guid, itemEntry, owner_guid, creatorGuid, giftCreatorGuid, count, duration, \
                         charges, flags, enchantments, randomPropertyId, transmogrifyId, durability, text, generated_loot) \
                         VALUES ({guid}, {entry}, {owner_low}, 0, 0, {take}, 0, '{} ', {flags}, '{enchant} ', {random_property}, 0, {}, 0, 0)",
                        charges.join(" "),
                        t.max_durability
                    ));
                    rows.push(format!(
                        "INSERT INTO character_inventory (guid, bag, slot, item, item_template) VALUES ({owner_low}, {bag_guid}, {slot}, {guid}, {entry})"
                    ));
                    let bag_slot = if bag == 0 { INVENTORY_SLOT_BAG_0 } else { bag };
                    push.get_or_insert((bag_slot, if take == count { u32::from(slot) } else { u32::MAX }, guid));
                }
            }
        }
        let _ = left;
        match self.chars.get_conn() {
            Ok(mut c) => {
                for r in &rows {
                    if let Err(e) = c.query_drop(r) {
                        eprintln!("mangosd-rs: storing item {entry}: {e}");
                    }
                }
            }
            Err(e) => eprintln!("mangosd-rs: storing item {entry}: {e}"),
        }
        for b in blocks {
            let mut data = UpdateData::default();
            data.add_block(b);
            out.push(data.packet(false));
        }
        if let Some((bag_slot, slot, _)) = push {
            let mut w = Writer::new();
            w.u64(owner).u32(0).u32(0).u32(1).u8(bag_slot).u32(slot).u32(entry).u32(0).u32(random_property as u32).u32(count);
            out.push(Packet::new(op::SMSG_ITEM_PUSH_RESULT, w.into_bytes()));
        }
        out
    }
}
