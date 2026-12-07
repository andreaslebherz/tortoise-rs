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
