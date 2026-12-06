# Port status (handoff)

Read this first when resuming. Updated at every milestone step. Plan: https://claude.ai/artifact/23yAF3QrrMWWXSGBgRatAS
Rules: never touch `~/tortoise-wow/server` or the live `tw_*` DBs; C++ changes only in `~/tortoise-wow/oracle`
(branch `oracle`); the user commits; report only at milestone gates.

## Milestones

| | State | Next step |
|---|---|---|
| M0 deterministic oracle | 6 fixes in. Remaining loaded leak: at tick 41 (grid-load wave, 15k entities spawn as bots log in) one spawned creature differs in ~1/4-1/10 loaded runs (v6: map 0, x2: Ursol'lok on map 1). Hypothesis: random draws off the tick thread (unseeded stream). Building: ORACLE_RAND_WATCH=1 makes Util.cpp draws on non-tick threads print `OFFTHREAD_RAND tick tid frames` to stdout.log (Determinism::IsTickThread set in BeginTick) | after build16: run 1000 bots 60 ticks with ORACLE_RAND_WATCH=1, grep OFFTHREAD_RAND in run/<name>/stdout.log, addr2line (addr - 0x555555554000 - 1) on mangosd; seed/route those draws; re-verify v-batch; gate |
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
