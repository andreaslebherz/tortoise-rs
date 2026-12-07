# M5, part 1: spells, spell book, auras, stats

The first half of M5 rebuilds a player as the C++ `Player::LoadFromDB` leaves it: every spell the character
knows, every aura on it, every number on its character sheet. Checked against the oracle with 300 bot logins
(all classes, levels 4 to 60), each dumped at the end of the C++ load.

| Piece | Check | Result |
|---|---|---|
| Spell table (spell_template + mods + derived flags) | `spell-check`, line per spell | 27,934 / 27,934 |
| Spell relations (ranks, learn links, skill abilities, talents) | `spell-check` | 17,011 / 17,011 lines |
| Spell book (state, active, dependent, disabled) | `book-check`, 300 logins | 300 / 300 |
| Aura holders (spell, caster, slot, duration, amounts) | `aura-check` | 8,011 / 8,018 |
| Every update field of the player (1282) | `fields-check` | 287 / 300 players fully equal |
| Login packets: INITIAL_SPELLS, spell modifiers, proficiencies | real login vs C++ capture | 268 spells in the same order, 67/67 and 7/7 byte-identical |

Findings worth telling:

- **The load order is the logic.** C++ loads skills, then saved auras, then spells, then items. A warrior's saved
  stance aura is applied while only skill-taught spells are known; spells learned afterwards see the stance and
  cast their stance passives. Weapon talents are applied before any weapon is equipped and get switched on
  later by the item loop. Replaying the same order was the whole trick.
- **unordered_map order reaches the wire.** The client gets its spell list in the iteration order of a C++
  `std::unordered_map`, and skill-taught spells are learned in that order too (which decides the order of
  proficiency packets). We now emulate libstdc++: a linked list with bucket entry points, prime bucket counts
  13, 29, 59, 127... Checked against 2,000 random key sets from g++ 13: all equal.
- **A spell with travel speed hits later, even on yourself.** Quiver haste has a projectile speed, so C++ delays
  the hit by the CC delay; the aura is not there when the load ends.
- **Ghosts cannot cast "at" anyone.** A dead player loading passives with an explicit target fails the cast,
  owner and pet area auras are skipped, and at the end everything not death-persistent is stripped.
- **Time since logout is unsigned.** C++ computes `uint32(now - logout)`. Our test database has logouts in the
  oracle's future, so the difference wraps to four billion seconds: conjured items vanish, rest XP is capped,
  offline-expiring auras are dropped. Reproducing the wrap made those fields match.
- **One wrong constant.** `PLAYER_FIELD_BYTES2` typed by hand as 0x4c8 instead of 0x4ec. The stat code now only
  uses indices checked against the generated field table.

Numbers for the talk: 18 new Rust modules/tools, about 5,000 lines; C++ oracle gained three dump hooks (tables,
players with spell book, auras and fields, failed login casts).
