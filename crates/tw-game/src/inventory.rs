/*!
 * @brief A player's items as `Player::_LoadInventory` places them: equipment, bag slots, backpack, bank,
 * bank bags, buyback, keyring, and items inside bags.
 */

use tw_db::CRow;
use tw_db::mysql::PooledConn;
use tw_db::mysql::prelude::Queryable;

pub const EQUIPMENT_SLOT_END: u8 = 19;
pub const INVENTORY_SLOT_BAG_START: u8 = 19;
pub const INVENTORY_SLOT_BAG_END: u8 = 23;
pub const INVENTORY_SLOT_ITEM_END: u8 = 39;
pub const BANK_SLOT_ITEM_END: u8 = 63;
pub const BANK_SLOT_BAG_END: u8 = 69;
pub const BUYBACK_SLOT_START: u8 = 69;
pub const BUYBACK_SLOT_END: u8 = 81;
pub const KEYRING_SLOT_START: u8 = 81;
pub const KEYRING_SLOT_END: u8 = 113;
/** @brief Slots of the player's own item array (`m_items`). */
pub const PLAYER_SLOTS_COUNT: usize = KEYRING_SLOT_END as usize;

/** @brief `HIGHGUID_ITEM` in the high word of a 64-bit item GUID. */
pub const ITEM_GUID_HIGH: u32 = 0x4000_0000;

pub const EQUIPMENT_SLOT_MAINHAND: u8 = 15;
pub const EQUIPMENT_SLOT_OFFHAND: u8 = 16;
pub const EQUIPMENT_SLOT_RANGED: u8 = 17;

/** @brief One item instance (`item_instance` joined with `character_inventory`). */
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemInstance {
    pub guid: u32,
    pub entry: u32,
    pub creator: u32,
    pub gift_creator: u32,
    pub count: u32,
    pub duration: u32,
    pub flags: u32,
    /** @brief 7 enchantment slots x (id, duration, charges). */
    pub enchantments: [u32; 21],
    pub random_property_id: i32,
    pub transmog: u32,
    pub durability: u32,
    pub bag: u32,
    pub slot: u8,
    /** @brief Spell charges per item spell (`charges` column). */
    pub charges: [i32; 5],
    /** @brief `text` column (ITEM_FIELD_ITEM_TEXT_ID). */
    pub text: u32,
}

impl ItemInstance {
    /** @brief `GetEnchantmentId`. */
    pub fn enchantment_id(&self, slot: usize) -> u32 {
        self.enchantments[slot * 3]
    }

    /** @brief `GetVisibleEntry`: the transmog appearance, else the entry. */
    pub fn visible_entry(&self) -> u32 {
        if self.transmog != 0 { self.transmog } else { self.entry }
    }

    /** @brief `IsBroken`: has durability and it is zero. */
    pub fn is_broken(&self, max_durability: u32) -> bool {
        max_durability > 0 && self.durability == 0
    }
}

/** @brief Where the loaded items ended up. */
#[derive(Clone, Debug, Default)]
pub struct Inventory {
    /** @brief `m_items`: the player's own slots. */
    pub slots: Vec<Option<ItemInstance>>,
    /** @brief Items inside bags: (bag slot, slot in bag, item). */
    pub in_bags: Vec<(u8, u8, ItemInstance)>,
    /** @brief Buyback price per buyback slot (`proto SellPrice * count`). */
    pub buyback_price: [u32; 12],
    pub buyback_time: [u32; 12],
    current_buyback: u8,
}

/** @brief Item template data the placement needs: max durability, bag size, sell price, container flag. */
pub trait ItemProtos {
    fn exists(&self, entry: u32) -> bool;
    fn max_durability(&self, entry: u32) -> u32;
    fn container_slots(&self, entry: u32) -> u32;
    fn sell_price(&self, entry: u32) -> u32;
    fn is_bag(&self, entry: u32) -> bool;
    fn flags(&self, entry: u32) -> u32;
}

/** @brief The oracle's virtual wall clock at tick 0 (`Deterministic.Epoch` default). */
pub const ORACLE_EPOCH: i64 = 1_796_385_600;

const ITEM_FLAG_CONJURED: u32 = 0x2;

impl Inventory {
    /** @brief Loads the character's items in the C++ query order (bag, slot) and places them.
     * `offline_secs`: time since logout as C++ computes it (`uint32(now - logout)`, so a logout in the
     * future wraps to a large value); conjured items vanish after 15 minutes. */
    pub fn load(c: &mut PooledConn, guid: u32, protos: &dyn ItemProtos, offline_secs: u32) -> Result<Self, String> {
        let e = |e: tw_db::mysql::Error| e.to_string();
        let rows: Vec<CRow> = c
            .exec_iter(
                "SELECT * FROM (SELECT creatorGuid, giftCreatorGuid, count, duration, charges, flags, enchantments, \
                 randomPropertyId, transmogrifyId, durability, text, bag, slot, item, itemEntry, generated_loot \
                 FROM character_inventory JOIN item_instance ON character_inventory.item = item_instance.guid \
                 WHERE character_inventory.guid = ?) as t ORDER BY bag,slot",
                (guid,),
            )
            .map_err(e)?
            .map(|r| r.map(CRow::new))
            .collect::<Result<_, _>>()
            .map_err(e)?;
        let mut inv = Inventory {
            slots: vec![None; PLAYER_SLOTS_COUNT],
            current_buyback: BUYBACK_SLOT_START,
            ..Default::default()
        };
        // bag item guid -> bag slot
        let mut bags: Vec<(u32, u8)> = Vec::new();
        for r in rows {
            let entry = r.u32(14);
            if !protos.exists(entry) {
                continue;
            }
            let mut item = ItemInstance {
                guid: r.u32(13),
                entry,
                creator: r.u32(0),
                gift_creator: r.u32(1),
                count: r.u32(2),
                duration: r.u32(3),
                flags: r.u32(5),
                random_property_id: i32::from(r.i32(7) as i16),
                transmog: r.u32(8),
                durability: u32::from(r.u32(9) as u16),
                bag: r.u32(11),
                slot: r.u32(12) as u8,
                ..Default::default()
            };
            let text = r.string(6);
            for (i, t) in text.split(' ').filter(|t| !t.is_empty()).take(21).enumerate() {
                item.enchantments[i] = t.parse::<i64>().map_or(0, |v| v as u32);
            }
            for (i, t) in r.string(4).split(' ').filter(|t| !t.is_empty()).take(5).enumerate() {
                item.charges[i] = t.parse::<i64>().map_or(0, |v| v as i32);
            }
            item.text = r.u32(10);
            if offline_secs > 15 * 60 && protos.flags(entry) & ITEM_FLAG_CONJURED != 0 {
                continue;
            }
            let max = protos.max_durability(entry);
            if item.durability > max {
                item.durability = max;
            }
            let slot = item.slot;
            if item.bag == 0 {
                if slot < BANK_SLOT_BAG_END || (KEYRING_SLOT_START..KEYRING_SLOT_END).contains(&slot) {
                    if protos.is_bag(entry)
                        && ((INVENTORY_SLOT_BAG_START..INVENTORY_SLOT_BAG_END).contains(&slot)
                            || (BANK_SLOT_ITEM_END..BANK_SLOT_BAG_END).contains(&slot))
                    {
                        bags.push((item.guid, slot));
                    }
                    if inv.slots[slot as usize].is_none() {
                        inv.slots[slot as usize] = Some(item);
                    }
                } else if (BUYBACK_SLOT_START..BUYBACK_SLOT_END).contains(&slot) {
                    let price = protos.sell_price(entry).wrapping_mul(item.count);
                    inv.add_to_buyback(item, price);
                }
            } else if let Some(&(_, bag_slot)) = bags.iter().find(|(g, _)| *g == item.bag) {
                let size = inv.slots[bag_slot as usize].as_ref().map_or(0, |b| protos.container_slots(b.entry));
                if u32::from(slot) < size && !inv.in_bags.iter().any(|(b, s, _)| *b == bag_slot && *s == slot) {
                    inv.in_bags.push((bag_slot, slot, item));
                }
            }
        }
        Ok(inv)
    }

    /** @brief `AddItemToBuyBackSlot` at login: the next slot, time = 30 h after login. */
    fn add_to_buyback(&mut self, item: ItemInstance, price: u32) {
        let mut slot = self.current_buyback;
        if self.slots[slot as usize].is_some() {
            let mut oldest_time = self.buyback_time[0];
            let mut oldest = BUYBACK_SLOT_START;
            for i in BUYBACK_SLOT_START + 1..BUYBACK_SLOT_END {
                if self.slots[i as usize].is_none() {
                    oldest = i;
                    break;
                }
                let t = self.buyback_time[(i - BUYBACK_SLOT_START) as usize];
                if oldest_time > t {
                    oldest_time = t;
                    oldest = i;
                }
            }
            slot = oldest;
        }
        let e = (slot - BUYBACK_SLOT_START) as usize;
        self.slots[slot as usize] = Some(item);
        self.buyback_price[e] = price;
        self.buyback_time[e] = 30 * 3600;
        if self.current_buyback < BUYBACK_SLOT_END - 1 {
            self.current_buyback += 1;
        }
    }

    /** @brief The item in one of the player's own slots. */
    pub fn at(&self, slot: u8) -> Option<&ItemInstance> {
        self.slots.get(slot as usize).and_then(Option::as_ref)
    }
}
