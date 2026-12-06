/*!
 * @brief The generated update-field table has the sizes the server uses (PLAYER_END 1282 was also measured
 * in the 2026-12-05 profile as the player update-field count).
 */

use tw_proto::update_fields::{corpse, item, object, unit};

#[test]
/** @brief End markers of each object type. */
fn end_markers() {
    assert_eq!(object::OBJECT_END, 6);
    assert_eq!(item::ITEM_END, 0x30);
    assert_eq!(unit::UNIT_END, 0xbc);
    assert_eq!(unit::PLAYER_END, 1282);
    assert_eq!(corpse::CORPSE_END, object::OBJECT_END + 0x20);
}
