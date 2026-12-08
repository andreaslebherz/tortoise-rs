#!/bin/sh
# @brief Brings a test character in the twrs_char copy back to life after oracle or Rust fights: no corpse,
# no ghost flag or ghost/wisp/sickness auras, no death history, full health (the loaders cap it), no rage.
# Optional position. Stop every server that has the character loaded first (C++ saves a lingering player later).
# Usage: tools/oracle/reset_test_char.sh <guid> [x y z map]
set -e
G=$1
[ -n "$G" ] || { echo "usage: $0 <guid> [x y z map]" >&2; exit 2; }
SQL="DELETE FROM corpse WHERE player = $G;
DELETE FROM character_aura WHERE guid = $G AND spell IN (8326, 20584, 15007);
UPDATE characters SET playerFlags = playerFlags & ~16, death_expire_time = 0, health = 1000000, power2 = 0
WHERE guid = $G;"
if [ -n "$5" ]; then
  SQL="$SQL UPDATE characters SET position_x = $2, position_y = $3, position_z = $4, map = $5 WHERE guid = $G;"
fi
mysql --defaults-file="$HOME/.config/tortoise-rs/my.cnf" -D twrs_char -e "$SQL"
echo "reset character $G"
