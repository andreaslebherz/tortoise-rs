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
