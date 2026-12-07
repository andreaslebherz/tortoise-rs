/*!
 * @brief Update fields of one object: the flat u32 array the client sees, a mirror of what was last sent,
 * and the C++ rules that turn them into the values part of create and values blocks for one viewer
 * (`Object::_SetCreateBits`, `_SetUpdateBits`, `Player::updateVisualBits`, `Object::BuildValuesUpdate`).
 *
 * Fields hold raw 32-bit words; float fields keep their bit pattern, as in the C++ union.
 */

use tw_proto::update_block::Values;
use tw_proto::update_fields::unit as player;
use tw_proto::update_fields::{container, corpse, dynamic_object, game_object, item, object, unit};

/** @brief Object type ids (`TypeID`). */
pub mod type_id {
    pub const ITEM: u8 = 1;
    pub const CONTAINER: u8 = 2;
    pub const UNIT: u8 = 3;
    pub const PLAYER: u8 = 4;
    pub const GAMEOBJECT: u8 = 5;
    pub const DYNAMICOBJECT: u8 = 6;
    pub const CORPSE: u8 = 7;
}

/** @brief Number of update fields of a type (`m_valuesCount`). */
pub fn values_count(type_id: u8) -> usize {
    usize::from(match type_id {
        type_id::ITEM => item::ITEM_END,
        type_id::CONTAINER => container::CONTAINER_END,
        type_id::UNIT => unit::UNIT_END,
        type_id::PLAYER => player::PLAYER_END,
        type_id::GAMEOBJECT => game_object::GAMEOBJECT_END,
        type_id::DYNAMICOBJECT => dynamic_object::DYNAMICOBJECT_END,
        type_id::CORPSE => corpse::CORPSE_END,
        _ => object::OBJECT_END,
    })
}

/** @brief Who a block is built for, as far as the generic rules need it. */
#[derive(Clone, Copy, Debug, Default)]
pub struct Viewer {
    /** @brief The viewer is the object itself (a player's own create block). */
    pub is_self: bool,
    /** @brief The viewer or the object is a game master (no scale clamp). */
    pub game_master: bool,
}

/**
 * @brief Per-viewer value rewrites that need game state (trainer and stable-master npc flags, tap and loot
 * dynamic flags, cross-faction raids, hidden health, quest-activated game objects, casting target).
 * Content systems implement it; `NoRewrite` sends stored values unchanged.
 */
pub trait ViewRewrite {
    /** @brief The value to send for `index`, given the stored word. */
    fn rewrite(&self, index: u16, stored: u32) -> u32;
}

/** @brief Sends stored values unchanged. */
pub struct NoRewrite;

impl ViewRewrite for NoRewrite {
    fn rewrite(&self, _index: u16, stored: u32) -> u32 {
        stored
    }
}

/** @brief Fields a player shows to other players (`Player::InitVisibleBits`). */
pub fn player_visible(index: u16) -> bool {
    use object::*;
    use player::*;
    const EQUIPMENT_SLOT_END: u16 = 19;
    const MAX_VISIBLE_ITEM_OFFSET: u16 = 12;
    const MAX_QUEST_OFFSET: u16 = 3;
    const ENCHANTMENT_SLOTS: u16 = 2;
    let single = [
        OBJECT_FIELD_GUID,
        OBJECT_FIELD_GUID + 1,
        OBJECT_FIELD_TYPE,
        OBJECT_FIELD_SCALE_X,
        UNIT_FIELD_CHARM,
        UNIT_FIELD_CHARM + 1,
        UNIT_FIELD_SUMMON,
        UNIT_FIELD_SUMMON + 1,
        UNIT_FIELD_CHARMEDBY,
        UNIT_FIELD_CHARMEDBY + 1,
        UNIT_FIELD_TARGET,
        UNIT_FIELD_TARGET + 1,
        UNIT_FIELD_CHANNEL_OBJECT,
        UNIT_FIELD_CHANNEL_OBJECT + 1,
        UNIT_FIELD_LEVEL,
        UNIT_FIELD_FACTIONTEMPLATE,
        UNIT_FIELD_BYTES_0,
        UNIT_FIELD_FLAGS,
        UNIT_FIELD_AURASTATE,
        UNIT_FIELD_BASEATTACKTIME,
        UNIT_FIELD_BASEATTACKTIME + 1,
        UNIT_FIELD_BOUNDINGRADIUS,
        UNIT_FIELD_COMBATREACH,
        UNIT_FIELD_DISPLAYID,
        UNIT_FIELD_NATIVEDISPLAYID,
        UNIT_FIELD_MOUNTDISPLAYID,
        UNIT_FIELD_BYTES_1,
        UNIT_FIELD_PETNUMBER,
        UNIT_FIELD_PET_NAME_TIMESTAMP,
        UNIT_DYNAMIC_FLAGS,
        UNIT_CHANNEL_SPELL,
        UNIT_MOD_CAST_SPEED,
        UNIT_NPC_EMOTESTATE,
        UNIT_FIELD_BYTES_2,
        PLAYER_DUEL_ARBITER,
        PLAYER_DUEL_ARBITER + 1,
        PLAYER_FLAGS,
        PLAYER_GUILDID,
        PLAYER_GUILDRANK,
        PLAYER_BYTES,
        PLAYER_BYTES_2,
        PLAYER_BYTES_3,
        PLAYER_DUEL_TEAM,
        PLAYER_GUILD_TIMESTAMP,
    ];
    if single.contains(&index)
        || (UNIT_FIELD_HEALTH..=UNIT_FIELD_MAXPOWER5).contains(&index)
        || (UNIT_FIELD_AURA..UNIT_FIELD_AURASTATE).contains(&index)
    {
        return true;
    }
    if (PLAYER_QUEST_LOG_1_1..PLAYER_QUEST_LOG_LAST_3).contains(&index) {
        return (index - PLAYER_QUEST_LOG_1_1).is_multiple_of(MAX_QUEST_OFFSET);
    }
    let items_end = PLAYER_VISIBLE_ITEM_1_CREATOR + EQUIPMENT_SLOT_END * MAX_VISIBLE_ITEM_OFFSET;
    if (PLAYER_VISIBLE_ITEM_1_CREATOR..items_end).contains(&index) {
        let at = (index - PLAYER_VISIBLE_ITEM_1_CREATOR) % MAX_VISIBLE_ITEM_OFFSET;
        let visual = PLAYER_VISIBLE_ITEM_1_0 - PLAYER_VISIBLE_ITEM_1_CREATOR;
        let properties = PLAYER_VISIBLE_ITEM_1_PROPERTIES - PLAYER_VISIBLE_ITEM_1_CREATOR;
        // creator (2 words), entry, enchantments, random properties (2 words, the second is padding)
        return at < 2
            || (visual..=visual + ENCHANTMENT_SLOTS).contains(&at)
            || at == properties
            || at == properties + 1;
    }
    false
}

/** @brief Float word sent as an integer: `uint32(float)`, negative attack times as 0. */
fn float_as_u32(word: u32) -> u32 {
    let f = f32::from_bits(word);
    if f < 0.0 { 0 } else { f as u32 }
}

/** @brief Update fields of one object. */
#[derive(Clone, Debug)]
pub struct Fields {
    type_id: u8,
    values: Vec<u32>,
    mirror: Vec<u32>,
}

impl Fields {
    /** @brief All-zero fields of a type, nothing sent yet. */
    pub fn new(type_id: u8) -> Self {
        let n = values_count(type_id);
        Self {
            type_id,
            values: vec![0; n],
            mirror: vec![0; n],
        }
    }

    /** @brief The object type. */
    pub fn type_id(&self) -> u8 {
        self.type_id
    }

    /** @brief Number of fields. */
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /** @brief True for a type without fields beyond the object header (never in practice). */
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /** @brief Stored word. */
    pub fn get(&self, index: u16) -> u32 {
        self.values[usize::from(index)]
    }

    /** @brief Stores a word. */
    pub fn set(&mut self, index: u16, value: u32) {
        self.values[usize::from(index)] = value;
    }

    /** @brief Stores a float. */
    pub fn set_f32(&mut self, index: u16, value: f32) {
        self.set(index, value.to_bits());
    }

    /** @brief Marks everything as sent (after the create block went out to every viewer). */
    pub fn sync_mirror(&mut self) {
        self.mirror.copy_from_slice(&self.values);
    }

    /** @brief Takes another field set's values as the mirror (what a client already has), so `changed`
     * lists the differences to it. */
    pub fn adopt_mirror(&mut self, old: &Fields) {
        if old.values.len() == self.mirror.len() {
            self.mirror.copy_from_slice(&old.values);
        }
    }

    /** @brief Fields changed since the mirror was synced. */
    pub fn changed(&self) -> impl Iterator<Item = u16> + '_ {
        (0..self.values.len())
            .filter(|&i| self.values[i] != self.mirror[i])
            .map(|i| i as u16)
    }

    /** @brief Whether a player's field reaches this viewer at all. */
    fn reaches(&self, index: u16, viewer: Viewer) -> bool {
        self.type_id != type_id::PLAYER || viewer.is_self || player_visible(index)
    }

    /**
     * @brief Values part of a create block: every non-zero field the viewer may see; a non-transport game
     * object always carries its dynamic flags.
     */
    pub fn create_values(&self, viewer: Viewer, transport: bool, view: &dyn ViewRewrite) -> Values {
        let mut indexes: Vec<u16> = (0..self.values.len() as u16)
            .filter(|&i| self.values[usize::from(i)] != 0 && self.reaches(i, viewer))
            .collect();
        if self.type_id == type_id::GAMEOBJECT && !transport {
            let dyn_flags = game_object::GAMEOBJECT_DYN_FLAGS;
            if let Err(at) = indexes.binary_search(&dyn_flags) {
                indexes.insert(at, dyn_flags);
            }
        }
        self.values_block(&indexes, viewer, view)
    }

    /** @brief Values block of changed fields; non-transport game objects add dynamic flags and animation progress. */
    pub fn update_values(&self, viewer: Viewer, transport: bool, view: &dyn ViewRewrite) -> Values {
        let mut indexes: Vec<u16> = self
            .changed()
            .filter(|&i| self.reaches(i, viewer))
            .collect();
        if self.type_id == type_id::GAMEOBJECT && !transport {
            for forced in [
                game_object::GAMEOBJECT_DYN_FLAGS,
                game_object::GAMEOBJECT_ANIMPROGRESS,
            ] {
                if let Err(at) = indexes.binary_search(&forced) {
                    indexes.insert(at, forced);
                }
            }
        }
        self.values_block(&indexes, viewer, view)
    }

    /** @brief Mask over all fields of the type and the values of the given (sorted) indexes. */
    fn values_block(&self, indexes: &[u16], viewer: Viewer, view: &dyn ViewRewrite) -> Values {
        let mut mask = vec![0u32; self.values.len().div_ceil(32)];
        let mut values = Vec::with_capacity(indexes.len());
        for &i in indexes {
            mask[usize::from(i) / 32] |= 1 << (i % 32);
            values.push(view.rewrite(i, self.wire_value(i, viewer)));
        }
        Values { mask, values }
    }

    /** @brief The generic per-field conversions of `BuildValuesUpdate` (no game state needed). */
    fn wire_value(&self, index: u16, viewer: Viewer) -> u32 {
        let word = self.get(index);
        let is_unit = matches!(self.type_id, type_id::UNIT | type_id::PLAYER);
        if !is_unit {
            return word;
        }
        let is_player = self.type_id == type_id::PLAYER;
        if index == object::OBJECT_FIELD_SCALE_X && is_player && !viewer.game_master {
            return f32::from_bits(word).clamp(0.5, 2.0).to_bits();
        }
        if (unit::UNIT_FIELD_BASEATTACKTIME..=unit::UNIT_FIELD_RANGEDATTACKTIME).contains(&index) {
            return float_as_u32(word);
        }
        let stat_ranges = [
            (player::PLAYER_FIELD_NEGSTAT0, player::PLAYER_FIELD_NEGSTAT4),
            (
                player::PLAYER_FIELD_RES_BUFF_MODS_POSITIVE,
                player::PLAYER_FIELD_RES_BUFF_MODS_POSITIVE + 6,
            ),
            (
                player::PLAYER_FIELD_RES_BUFF_MODS_NEGATIVE,
                player::PLAYER_FIELD_RES_BUFF_MODS_NEGATIVE + 6,
            ),
            (player::PLAYER_FIELD_POSSTAT0, player::PLAYER_FIELD_POSSTAT4),
        ];
        if stat_ranges.iter().any(|&(a, b)| (a..=b).contains(&index)) {
            return f32::from_bits(word) as u32;
        }
        if index == unit::UNIT_MOD_CAST_SPEED && f32::from_bits(word) < 0.001 {
            return 0;
        }
        word
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief Other players see only visual fields; floats in attack times go out as integers. */
    fn player_create_for_others() {
        let mut f = Fields::new(type_id::PLAYER);
        f.set(object::OBJECT_FIELD_GUID, 7);
        f.set(object::OBJECT_FIELD_TYPE, 0x19);
        f.set_f32(object::OBJECT_FIELD_SCALE_X, 3.0);
        f.set_f32(unit::UNIT_FIELD_BASEATTACKTIME, 2000.0);
        f.set(player::PLAYER_NEXT_LEVEL_XP, 400);
        let others = f.create_values(Viewer::default(), false, &NoRewrite);
        let sent: Vec<_> = others.fields().collect();
        assert_eq!(
            sent,
            vec![
                (0, 7),
                (2, 0x19),
                (4, 2.0f32.to_bits()),
                (usize::from(unit::UNIT_FIELD_BASEATTACKTIME), 2000),
            ]
        );
        assert_eq!(
            others.mask.len(),
            usize::from(player::PLAYER_END).div_ceil(32)
        );
        let own = f.create_values(
            Viewer {
                is_self: true,
                game_master: false,
            },
            false,
            &NoRewrite,
        );
        assert_eq!(own.values.len(), 5);
    }

    #[test]
    /** @brief Game objects always carry dynamic flags; updates list only changed fields. */
    fn game_object_blocks() {
        let mut f = Fields::new(type_id::GAMEOBJECT);
        f.set(object::OBJECT_FIELD_GUID, 9);
        let v = f.create_values(Viewer::default(), false, &NoRewrite);
        assert_eq!(v.fields().map(|(i, _)| i).collect::<Vec<_>>(), vec![0, 19]);
        f.sync_mirror();
        f.set(object::OBJECT_FIELD_ENTRY, 5);
        let u = f.update_values(Viewer::default(), true, &NoRewrite);
        assert_eq!(u.fields().collect::<Vec<_>>(), vec![(3, 5)]);
    }
}
