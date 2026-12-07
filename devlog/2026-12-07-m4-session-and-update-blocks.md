# 2026-12-07 M4: a Rust world server that says hello

## What exists now

`mangosd-rs`, the first Rust world-server binary:

- **World socket.** Challenge seed, the session-key proof from CMSG_AUTH_SESSION (account, both seeds, key), bans, build and
  OS checks, header encryption, ping answered on the socket thread.
- **World loop.** A fixed 50 ms tick. Socket threads only queue packets. Each tick handles every session in account order,
  then sends in account order, so arrival order between clients never reaches the wire.
- **Character list over the network.** A headless client logs in through `realmd-rs` and `mangosd-rs` and receives a
  character list that is byte-identical to the one the C++ server sends (10 characters, 1,659 bytes).

## Byte checks against the C++ server

| Piece | Check | Result |
|---|---|---|
| Character list | `enum-check` on the capture from `mangosd-rs` | identical |
| Login packets from the database: world position, account data times, message of the day, rest start, bind point, tutorial flags, action bar | `login-check` vs. the C++ capture | 7 of 7 identical |
| Update packets (create, values, out-of-range blocks) | `update-roundtrip`: decode and re-encode every update packet in the oracle dumps | 2,033 of 2,033 packets, about 41k blocks |
| Which fields a create block carries, with which values | `create-check`: the oracle now notes an object's fields when it builds a create block; Rust rebuilds the block from them | 1,289 of 1,307 identical |

The 18 create blocks that differ are worth a look. In every one, the different field is one that the C++ server rewrites
for each viewer from game state:

- dynamic flags: tapped by you, tapped by someone else, lootable
- NPC flags: the trainer flag only for the right class, the stable master only for hunters, the flight master hidden
  while the NPC has a quest for you
- quest-activated game objects

In Rust that becomes a hook (`ViewRewrite`) that the quest and loot systems fill in later. The kernel stays free of game
rules.

## Findings

- **The addon handshake.** The live Turtle core answers the addon list with an anticheat variant that writes an account
  fingerprint into four Blizzard addons. The Rust server answers like the GPL vMaNGOS handler, Turtle-signed addons
  included. Anticheat is out of scope for a solo server.
- **Spell list order.** The C++ server sends the spell list in `unordered_map` order. The client doesn't care, so Rust
  sends it in spell-id order and the check compares it as a set. Of Hexstrike's 268 spells only 161 are in the database;
  the rest come from skill lines, lower ranks and race defaults. That is spell-system work (M5).
- **Floats on the wire.** Attack times and player stat fields are floats inside the server, but the C++ server sends
  them as integers. The field store keeps raw words, as the C++ union does, and converts on the way out.
- **The transport field.** A game object flagged as a transport carries one more u32 in its movement block: path
  progress, or the server's ms time. The round trip found it on the first ship in sight.

## Next

- A per-map entity store (arena + fields + movement) that builds create and values blocks itself.
- Visibility: who sees what, in GUID order.
- The full login sequence once spells (M5) and items (M6) can fill the player's own object.

## Later that day: the real client

The 1.12 client on Windows, realmlist pointed at `realmd-rs`, logged in as RSTEST, picked the realm "Tortoise RS" and
entered the world as Hexstrike, served entirely by the two Rust binaries. The world is empty (no creatures, no other
players yet), but the character stands in it. The first packets the client sends that have no handler yet are the
to-do list for the next steps: active mover, chat, channel join, zone update, item queries, mail time, raid info,
battleground status, GM ticket.

## Evening: creatures, names, chat

With the client gone quiet, the next pieces went in against the oracle the same way as before:

| Piece | Check | Result |
|---|---|---|
| Status queries the client sends after login (raid locks, GM ticket, mail, meeting stone) | probe against both servers | 4 of 4 identical |
| Creature fields from the database | `creature-check`: every creature the oracle showed the recorded account | 411 of 468 identical; 50 differ only in combat state or what their auras set; 7 are one scripted chicken |
| Which creatures a player sees | `create-list` at Hexstrike's spot on both servers | the same 66 creatures |
| Their create blocks | field by field | 37 identical; the rest differ only in random draws (level, model) and one creature walking a path |
| Creature names (CMSG_CREATURE_QUERY) | 27 queries | 27 identical |
| Chat (say, yell, emote, whispers, channels) | scripted chat on both servers | 13 of 15 identical |

Findings:

- **Off-hand damage is halved by default.** The unit constructor sets a 50 % modifier on off-hand damage; creature
  templates carry full damage. The check caught it on the first run (Rust double, C++ half).
- **The PvP flag is cleared, not kept.** `UpdateEntry` calls `SetPvP(false)` unless the template's extra flags ask for
  PvP, so a template whose unit flags include PvP still spawns without it. That fix alone made 56 more creatures match.
- **Visibility is flat.** C++ measures sight in 2D and adds both objects' bounding radii; a crab 252 yards away in 3D
  but 246 in 2D is visible at a range of 250. Spirit healers are invisible to the living.
- **Two small constants.** The player's own create block is a plain create, not a "new object" create, and the turn
  rate is 3.141594, a literal in the C++ table, not pi.
- **C++ answers one client's packets in categories.** Chat, channel joins, map packets and database queries each run
  at their own point of the tick, so a burst of chat and joins comes back in a different order than it was sent.
  For one human client that is noise; for in-process bots it is part of what the kernel must reproduce.

## Night: game objects, events, pools, items

| Piece | Check | Result |
|---|---|---|
| Game object fields | `gameobject-check` on the oracle dump | 252 of 252 identical |
| Game object names (CMSG_GAMEOBJECT_QUERY) | every 40th template | 531 of 531 identical |
| Which game objects a player sees | `create-list` at Hexstrike's spot | 14 of 15; the 15th is a tree C++ rolled from a pool and Rust did not |
| Item answers (CMSG_ITEM_QUERY_SINGLE) | every item template, on both servers | 26,544 of 26,544 identical |

Findings:

- **Some spells exist only in `spell_mod`.** The item check came out 20 short: C++ knew spells that are not in
  `spell_template` at all. The Turtle build sets `ENABLE_INSERT_NEW_SPELLS`, and every `spell_mod` row for a missing id
  creates an empty spell, then fills in the columns it sets. "Deprecated Ham Sandwich" is one of them. The spell system
  (M5) has to load spells the same way.
- **Spawns are not a table, they are a decision.** Two filters run before anything appears: game events (a spawn bound
  to event 12 exists only while event 12 runs, one bound to -12 only while it does not) and pools (a pool spawns a few
  of its members at random; mother pools pick child pools). Around Hexstrike, three ore veins share each spot and a
  mother pool keeps 8 of 17 such spots alive in the Eastern Kingdoms. Without pools, Rust showed eight veins where C++
  showed none.
- **The C++ oracle keeps running.** `oracle.py serve` leaves the server up until `oracle.py stop`; three later serves
  could not bind the port, and their probes quietly talked to the first process. Comparisons stayed valid (same
  database), but chat state from one run leaked into the next. Stop before serve.

## Late: reputations, the cell index, one scenario end to end

- **Reputation list.** SMSG_INITIALIZE_FACTIONS is identical for all nine test characters (four races, several
  classes). The packet announces 64 entries and then writes 69: Turtle added factions and widened the loop, not the
  count.
- **Cells.** Creatures and game objects now sit in a per-map cell index in `tw-kernel` (arena plus 33-yard cells,
  queries visit cells row by row). Doors and other objects seen from farther away live on a separate list, as C++
  keeps them "active". Same visible sets as the full scan.
- **Character creation moved to M6.** `Player::Create` needs base stats, default spells and skills, and the inventory
  logic that equips starting items. None of that exists before M5 and M6.

One scenario through both servers (Hexstrike logs in, runs the chat script, takes one step):

| | C++ | Rust | identical |
|---|---:|---:|---:|
| packets | 148 | 33 | 23 |

The ten Rust packets that differ: two carry the wall clock, three are chat (honor rank, dispatch order), INITIAL_SPELLS
and the update objects need the spell and stat systems, and two are a test artifact: C++ saves a character a few
seconds after its client drops, which landed after the test had reset the position. The 115 packets only C++ sends
belong to M5 and M6: 67 spell modifiers, proficiencies, pet spells, auras, creature motion, friend lists, world
states, weather.
