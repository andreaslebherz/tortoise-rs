# 2026-12-06 M0: the C++ server replays itself exactly

## Goal

Before porting anything, the reference server must produce the same world, tick for tick, every time it
runs the same scenario. Then "Rust behaves like C++" becomes a byte comparison instead of an argument.

## What it took

All in the `oracle` worktree, behind `Deterministic.Enable` (off by default) and the build option
`ORACLE_DETERMINISM`:

| Source of run-to-run noise | Fix |
|---|---|
| wall clock: 724 `time()` calls, 502 `getMSTime()` calls | virtual clock: exactly 50 ms per tick, no sleeping; `time()` redirected at link time (`--wrap`), so libraries keep the real clock |
| random numbers: one Mersenne Twister per thread | reseeded from (seed, tick, phase) at the start of each world phase, each map update and each unit's movement update |
| other random sources: 160 sites, `std::random_device`, `rand()`, clock-seeded engines | `random_device` and `rand()` redirected at link time; clock seeds in bot code read the virtual clock |
| maps updated on parallel threads | one after another, in map id order |
| database: async queries on worker threads, callbacks on a 6-thread pool | every queued operation runs at once in call order; callbacks run in queue order |
| async packet thread, async task pool | run inline at fixed points of the tick |
| containers ordered by memory address | ASLR off for the run, plus GUID-sorted iteration where order reaches packets or random draws |
| bot time budgets (steady clock) | read the virtual clock, so the number of bots acting per tick no longer depends on CPU speed |
| waits on other threads' progress | skipped (nothing runs in parallel) |

Plus a trace writer: per tick and map a digest of every entity (GUID, position to 1/1000 yard, all update
fields); per tick and session a digest of every packet sent, bots included; optional one line per entity.

## Bumps on the way

- The linker resolves static archives in order, so `g3dlite` (linked after `libshared`) could not find the
  `rand()` redirect. Fix: `--undefined` for the redirect symbols.
- The project overwrites directory-level compile definitions after `add_definitions`; the define had to go
  into its own `DEFINITIONS` list.
- `mysqldump` wrote trigger owners as `/*!50017 DEFINER=... */`; a too-strict regex left a stray `*/`.
- The serial map loop incremented a "continents finished" counter that the parallel version resets first,
  tripping an assertion on tick 1.
- Bots only log in when a real player is online (`RandomBotLoginWithPlayer`), so the first "10 bot" run
  had no bots at all.

## Result

RESULTS_PLACEHOLDER
