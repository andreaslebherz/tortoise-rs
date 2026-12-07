# Port status (handoff)

Read this first when resuming. Updated at every milestone step. Plan: https://claude.ai/artifact/23yAF3QrrMWWXSGBgRatAS
Rules: never touch `~/tortoise-wow/server` or the live `tw_*` DBs; C++ changes only in `~/tortoise-wow/oracle`
(branch `oracle`); the user commits; report only at milestone gates.

## Milestones

| | State | Next step |
|---|---|---|
| M0 deterministic oracle | DONE 2026-12-07. 8 fixes (DB clock, chat thread, real-clock threads, motion order, tutorial flags, update flush order, game time at load, active-object visibility order). Gate: 1000 bots 8/8 loaded identical, 1200-tick pair, 1 h apart, 10 and 0 bot pairs | - |
| M0b client recorder | not started | record inbound packets of real sessions with tick numbers, replay them into headless sessions |
| M1 realmd-rs | code complete; 200 C++ SRP6 vectors match; auth-probe login/realm list/reconnect OK on `twrs_logon` | gate needs the real client: ask user to allow swapping live realmd for `realmd-rs -c server/etc/realmd.conf` for a test login |
| M2 protocol | opcodes (826), header crypt, framing; `world-probe` passes against the C++ oracle: realmd-rs login, encrypted world auth (build 5875 on the world socket), Turtle char create (+challengeMask u32), enter world, 321 packets/27 kinds in 8 s | packet capture + typed packet round-trips need the M0b recorder |
| M3 data | DBC (43 files), terrain (2805 tiles), vmaps (20k queries), header cipher: bit-identical to C++. mmaps: vendored vMaNGOS Detour (`detour-sys`, 64-bit poly refs), all 1434 continent tiles load, Brill path test. World-DB loaders moved to the system milestones (M5 creatures/spells, M6 items/quests), checked by replay parity there | mmap parity vs C++ PathFinder belongs to M5 (movement); M3 gate report |
| M4 kernel | design draft `docs/kernel-design.md`; done: `tw-kernel` arena + cell grid (C++ cell math, 1024 cells/side, axis swap), `tw-common::rng` MTRand port (vMaNGOS twist quirk, 21k draws equal), `tw-proto::update_fields` (generated, PLAYER_END 1282), `tw-testkit::digest` (trace hashes); char enum byte-identical with C++ (`enum-check`: 10 chars, 10 races, lvl 1-60 geared, 1659 bytes; test chars moved to RSTEST in twrs copy); `mangosd-rs` session layer: world socket auth (seed, proof, bans, build, OS), header crypt, GPL addon reply (anticheat fingerprint not ported), ping, 50 ms tick handling sessions in account order; probe via realmd-rs + mangosd-rs gets a char list byte-identical to C++ ; login packets from DB byte-identical with C++ (`login-check`: verify world, account data times, MOTD, rest start, bind point, tutorials, action buttons; capture `oracle/run/m4-login/capture.txt`) | login: INITIALIZE_FACTIONS (DBC), SETTIMESPEED (local-time bitfield). SMSG_INITIAL_SPELLS moved to M5: C++ sends 268 spells for Hexstrike, only 161 are in character_spell (rest: skill-line rewards, lower ranks, race/class defaults); its order is unordered_map order, compare as a set, Rust sends by spell id. Spell mods/proficiencies and player create block also M5/M6. Update block codec (`tw-proto::update_block`): `update-roundtrip` decodes and re-encodes all 2033 update packets of the oracle dumps (39k create, 1.5k values blocks) byte-identically; kernel field store (`tw-kernel::fields`: create/update values, player visible bits, float-as-int fields, `ViewRewrite` hook for per-viewer game-state rewrites): `create-check` on `oracle/run/m4-create` (oracle now writes `C` lines = fields at create-block build time for the dump account) rebuilds 1289/1307 C++ create blocks exactly; the 18 others differ only in dynamic flags (tap/loot), npc flags (trainer/flight) and GO quest dyn flags = ViewRewrite cases for M5/M6. M4 player (`tw-world::player`, DB + ChrRaces/ChrClasses/CreatureDisplayInfo/ModelData + display addon + xp table): `player-check 1 oracle/run/m4-login/capture.txt` = 64 fields equal to the C++ self block (explored zones, xp, model, health/power, bytes, coinage); differing/missing fields all belong to later systems (weapons attack times, PvP/combat unit flags, honor rank bytes, AFK/PvP player-flag reset, stats, skills, inventory, quest log, buyback, honor). mangosd-rs enters the world: CMSG_PLAYER_LOGIN sends the login packets + INITIAL_SPELLS (character_spell, id order) + SETTIMESPEED (UTC) + the self create block (CREATE_OBJECT2, flags 0x71); name query, query time, movement (position kept), instant logout. world-probe via realmd-rs + mangosd-rs: in world, 11 packets. Test chars: oracle runs restore the snapshot and reset them; move guids 2,29,10,6,1,70,3,5,7 back to account 199 (RSTEST) in twrs_char. Realm "Tortoise RS" (id 2, 127.0.0.1:8191) added to twrs_logon.realmlist (snapshot restores drop it). 2026-12-07: REAL CLIENT (1.12, Windows) logged in via realmd-rs + mangosd-rs (BindIP 0.0.0.0 in oracle/run/*-rs) and entered the world as Hexstrike; M1 gate also passed (realmd-rs on 3725, live untouched). Unhandled client opcodes seen: SET_ACTIVE_MOVER, MESSAGECHAT, TUTORIAL_FLAG, REQUEST_RAID_INFO, GMTICKET_GETTICKET, QUERY_NEXT_MAIL_TIME, BATTLEFIELD_STATUS, MEETINGSTONE_INFO, MOVE_TIME_SKIPPED, ZONEUPDATE, JOIN_CHANNEL, ITEM_QUERY_SINGLE. Next: char create, visibility + other players, creatures standing (creature + creature_template), chat; object/entity model, update create blocks |

## Git

This repo is the tracking repo: commit per finished step, push at gates. Remote: andreaslebherz/tortoise-rs on GitHub (private), pushed at gates. C++ oracle changes: `tools/oracle/export-patches.sh` -> `oracle/patches/`.

## How to run things

```
export PATH=$HOME/.cargo/bin:$PATH          # Rust toolchain (not on PATH by default)
cargo test --release                         # all Rust tests (48 at last count)
python3 -I tools/oracle/oracle.py run NAME --bots N --ticks T --seed S [--detail]
./target/release/digest-diff A/trace.txt B/trace.txt
cmake --build ~/tortoise-wow/oracle/build --target mangosd -j6   # oracle rebuild (full: ~22 min)
```

DB: user `tortoise_rs`, creds `~/.config/tortoise-rs/my.cnf`; copies `twrs_*`; snapshot `oracle/run/snapshots/base`
(each oracle run restores it and recreates test account RSTEST/rstest).
