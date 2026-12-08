# Oracle tools

The C++ server built from `~/tortoise-wow/oracle/core` (branch `oracle`, separate build in
`~/tortoise-wow/oracle/build`, option `ORACLE_DETERMINISM=ON`, `-ffp-contract=off`) is the reference the
Rust code is tested against. Nothing here writes to `~/tortoise-wow/server` or the live `tw_*` databases.

## oracle.py

```
python3 -I tools/oracle/oracle.py snapshot base          # dump twrs_* to oracle/run/snapshots/base
python3 -I tools/oracle/oracle.py run r1 --bots 10 --ticks 600 --seed 7 [--detail]
python3 -I tools/oracle/oracle.py serve live --bots 0    # normal mode, background, port 8190
python3 -I tools/oracle/oracle.py stop live
```

`run` restores the snapshot, writes a per-run config (twrs_* databases, port 8190, LLM chat and bot
telemetry off, helper threads at 1, `Deterministic.*` keys), starts mangosd with ASLR off and leaves the
replay trace in `oracle/run/<name>/trace.txt`. Compare two runs with
`cargo run -p tw-testkit --bin digest-diff -- a/trace.txt b/trace.txt`.

Every restore recreates the test account `RSTEST` (password `rstest`) for the headless clients.

## srp6_kat.cpp

Known-answer vectors for the server side of SRP6, computed with the C++ `BigNumber`/`Sha1Hash`:

```
C=~/tortoise-wow/oracle/core
g++ -std=c++17 -O1 -I$C/src/shared -I$C/src/framework -I$C/dep/include -I../oracle/build \
    -I../oracle/build/src/shared tools/oracle/srp6_kat.cpp $C/src/shared/Auth/BigNumber.cpp \
    $C/src/shared/Auth/Sha1.cpp -lcrypto -o /tmp/srp6_kat
/tmp/srp6_kat > crates/tw-auth/tests/fixtures/srp6_cpp.txt
```

## melee_kat (L1 melee formulas)

`extract_functions.py` copies the white-swing functions verbatim out of `Unit.cpp` and `Object.cpp`
(`CalculateMeleeDamage`, `RollMeleeOutcomeAgainst`, miss/crit/dodge/parry/block chances, `MeleeDamageBonusDone`
/`Taken`, armor, aura totals, weapon/defense skill, `GetLevelForTarget`); `melee_kat_stubs.h` gives them stub
units that answer from harness inputs. Cases come from a seeded generator:

```
python3 -I tools/oracle/melee_cases.py 3000 > crates/tw-game/tests/melee_cases.txt
tools/oracle/melee_kat.sh ~/tortoise-wow/oracle/core < crates/tw-game/tests/melee_cases.txt \
    > crates/tw-game/tests/melee_cpp.txt
cargo test --release -p tw-game --test melee_parity
```

Resists use the verbatim `GetSpellResistChance` and `RollMagicResistanceMultiplierOutcomeAgainst` inside a stub
`CalculateDamageAbsorbAndResist` (its absorb, mana shield and split-damage loops need auras the harness has not).
Not covered: absorb auras, weapons with a second damage school, pet happiness, PvP defense (max skill).
