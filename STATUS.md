# Port status (handoff)

Read this first when resuming. Updated at every milestone step. Plan: https://claude.ai/artifact/23yAF3QrrMWWXSGBgRatAS
Rules: never touch `~/tortoise-wow/server` or the live `tw_*` DBs; C++ changes only in `~/tortoise-wow/oracle`
(branch `oracle`); the user commits; report only at milestone gates.

## Milestones

| | State | Next step |
|---|---|---|
| M0 deterministic oracle | fixed: DB clock, channel broadcaster, real-clock threads, motion GUID order, uninitialised tutorial flags. Verified: 0 bots z0=z1; 10 bots 8/8 loaded; 1000 bots s1=s2 (1200 ticks), r0=r2 loaded. Open: rare loaded leak, account 18 tick 22: two 1-block SMSG_COMPRESSED_UPDATE_OBJECT (values for players 0x90/0x92) swap order. Not SendObjectUpdates (pool never gets work; my det guard there is a no-op, revert it). Running: m0-u0..u6 with ORACLE_NOTE_ACCOUNT=18, `U tick acct frames` backtraces from UpdateData::Send | resolve frames with addr2line -e oracle/build/src/mangosd/mangosd (ASLR off, PIE: subtract base from /proc maps or use backtrace_symbols); fix the unordered loop; remove U instrumentation or keep behind env; re-verify; gate report + push |
| M0b client recorder | not started | record inbound packets of real sessions with tick numbers, replay them into headless sessions |
| M1 realmd-rs | code complete; 200 C++ SRP6 vectors match; auth-probe login/realm list/reconnect OK on `twrs_logon` | gate needs the real client: ask user to allow swapping live realmd for `realmd-rs -c server/etc/realmd.conf` for a test login |
| M2 protocol | opcodes (826), header crypt, framing; `world-probe` passes against the C++ oracle: realmd-rs login, encrypted world auth (build 5875 on the world socket), Turtle char create (+challengeMask u32), enter world, 321 packets/27 kinds in 8 s | packet capture + typed packet round-trips need the M0b recorder |
| M3 data | DBC (43 files), terrain (2805 tiles), vmaps (20k queries), header cipher: bit-identical to C++. mmaps: vendored vMaNGOS Detour (`detour-sys`, 64-bit poly refs), all 1434 continent tiles load, Brill path test. World-DB loaders moved to the system milestones (M5 creatures/spells, M6 items/quests), checked by replay parity there | mmap parity vs C++ PathFinder belongs to M5 (movement); M3 gate report |
| M4 kernel | design draft `docs/kernel-design.md`; done: `tw-kernel` arena + cell grid (C++ cell math, 1024 cells/side, axis swap), `tw-common::rng` MTRand port (vMaNGOS twist quirk, 21k draws equal), `tw-proto::update_fields` (generated, PLAYER_END 1282), `tw-testkit::digest` (trace hashes) | object/entity model, map update loop in compat order, session layer |

## Git

This repo is the tracking repo: commit per finished step, push at gates. Remote: andreaslebherz/tortoise-rs on GitHub (private), pushed at gates. C++ oracle changes: `tools/oracle/export-patches.sh` -> `oracle/patches/`.

## How to run things

```
export PATH=$HOME/.cargo/bin:$PATH          # Rust toolchain (not on PATH by default)
cargo test --release                         # all Rust tests (39 at last count)
python3 -I tools/oracle/oracle.py run NAME --bots N --ticks T --seed S [--detail]
./target/release/digest-diff A/trace.txt B/trace.txt
cmake --build ~/tortoise-wow/oracle/build --target mangosd -j6   # oracle rebuild (full: ~22 min)
```

DB: user `tortoise_rs`, creds `~/.config/tortoise-rs/my.cnf`; copies `twrs_*`; snapshot `oracle/run/snapshots/base`
(each oracle run restores it and recreates test account RSTEST/rstest).
