# M5, part 2: fighting, chasing, looting, dying

The second half of M5 so far turns the standing world into a playable one. A player can attack a creature, the
creature notices players, chases along the navigation mesh, hits back, dies, drops loot and money. The player
can die too: release as a ghost, run back or use the spirit healer. All of it was play-tested live on the real
1.12 client (port 8191), with a second headless client recording what the server sent.

| Piece | Check | Result |
|---|---|---|
| Melee attack table, damage, armor, crits/glancing/crushing | formula port of `Unit::CalculateMeleeDamage` | playable; scenario check vs C++ still open |
| Kill XP with rested bonus, level up | probe kill | XP 165 = 110 + 55 rested, level 35 -> 36 |
| Path finding (`PathInfo`: corridor, smooth path, shortcuts) | `path_kat`: PathFinder.cpp compiled verbatim against stubs, 500 spawn-to-spawn paths | 500 / 500 bit-identical |
| Chase (`ChaseMovementGenerator`, random attack point) | same mob, Rust vs C++ | 6 vs 5 path points, both end at the same height |
| Loot tables, groups, references, money | probe kill + loot | drops match the mob's table |
| Death, ghost, corpse, graveyard, spirit healer | same death recorded on C++ and Rust | spell go, aura durations, speeds, water walk, gossip, corpse query byte-identical |
| Aggro range (`AggressorAI::MoveInLineOfSight`) | standing next to an ooze | attacked from 10 yards |

Findings worth telling:

- **Port the path finder, not the paths.** Detour stays C (vendored), but the 1,000 lines of C++ around it
  (`PathInfo`) became Rust. To prove it, a tiny harness compiles the original `PathFinder.cpp` unchanged, with
  fake `Unit`, `Map` and `MMapManager` headers next to it, and answers the same 500 queries. Every point of
  every path matched to the bit on the first run.
- **"The C++ source says so" is not proof.** I copied a guard from `WriteLinearPath` that seemed to leave out the
  middle point of three-point paths, and kept it "for fidelity". The real C++ packets always carry that point.
  On the live client the creature read past the end of the packet and sank into the ground. Rule since then:
  the oracle's packets beat my reading of its code.
- **Watching from inside the game.** To debug what the user saw, a second test character logs into the user's
  server, stands next to them and records every packet. A 60-line Python script turns the movement packets into
  readable paths. Three recordings found two bugs in minutes: the missing path point and a too-short melee reach
  in the "target unreachable" timer, which made mobs give up while standing next to you.
- **Leashing is about time, not distance from home.** My first leash (40 yards from the spawn point) made mobs
  turn back early and run home straight through hills. C++ measures from where the fight started (50 yards for
  both sides), and a mob only gives up after 12 seconds in which nothing renewed its leash: getting hit or
  standing still renews it. Kiting a mob far without hitting it resets it, as in the original game.
- **Mobs don't chase smoothly in vanilla either.** A creature stops once you are in melee range and only moves
  again when you leave it. PvE has no melee "leeway" (the PvE line in C++ is commented out); the only help is
  aiming 0.2 s ahead of a running player.
- **The client must agree before you move it.** After release, C++ waits until the client has acknowledged the
  ghost's new speeds and water walking before teleporting it to the graveyard. A test client that never
  acknowledges sees the teleport only after a timeout, which looked like a bug until the rule was clear.
- **Ghost speed is a configuration value.** The ghost aura gives +25 %; the other factor of 2 comes from
  `Death.Ghost.RunSpeed.World`, applied only while the body is still a corpse.
- **Test data has memory.** The C++ server keeps a disconnected player in the world and saves it later, over any
  database edit made in between. Earlier deaths left corpses, a ghost flag, the ghost aura and a death counter
  that doubled the corpse reclaim delay. Oracle runs now start with the server stopped and a reset script.

Numbers for the talk: about 4,500 new lines in this part (path finder, terrain queries, loot, death, chase,
aggro), three new tools (`path_kat`, `update-dump`, watch mode of `world-probe`). Open in M5: damage auras and
procs, item pickup (M6 inventory), creature AI scripts, spells cast by players, a recorded fight compared
packet by packet with C++.
