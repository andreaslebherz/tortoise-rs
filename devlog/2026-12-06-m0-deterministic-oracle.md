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

| Run set | Ticks | Result |
|---|---:|---|
| 0 bots, 3 runs | 300 | identical; 18,458 entities hashed per tick, map state changes every tick |
| 10 bots, 3 runs | 1,200 | identical after the database-clock fix (below); bots take 350-510 turns per 30 s |
| 1,000 bots, 3 runs | 1,200 | identical; 108,618 per-session packet digests, 32,705 bot turns per 30 s |
| seed 8 vs seed 7 | 1,200 | diverges at tick 1 (as it must) |

Final gate (2026-12-07, after the race hunt below, all eight fixes in):

| Run set | Ticks | Result |
|---|---:|---|
| 1,000 bots, reference + 8 runs with 4 cores of busy-loop load | 300 | all 8 identical to the reference |
| 1,000 bots, pair | 1,200 | identical |
| 1,000 bots, runs about 1 h apart | 300 | identical |
| 10 bots, pair | 300 | identical |
| 0 bots, pair | 300 | identical |

M0 is done: the C++ server is a reproducible oracle. Same snapshot + same seed = same bytes on the wire,
whatever the machine is doing and whatever the wall clock says.

### The last leak: the database has its own clock

With everything above in place, runs a few minutes apart matched, but runs 25 minutes apart did not: at
tick 21 every bot that logged in received login packets with the same count and different bytes. A packet
dump option (`Deterministic.PacketDumpAccount`) and a consecutive pair of runs showed nothing; the drift was
coarse, so it had to come from a clock outside the process. MariaDB evaluates `NOW()` and
`UNIX_TIMESTAMP()` itself. Fix: in deterministic mode every connection issues `SET timestamp = <virtual
time>` before its queries (cached per connection, one statement per tick at most). Runs 19 minutes apart
are now byte-identical, packet dumps included.

### Cost of determinism

A 1,000-bot run of 1,200 ticks takes about 330 s wall time including a 33 s world load: about 250 ms per
tick, five times slower than the 50 ms real tick. Everything runs on one thread, every database call is
synchronous, and the trace writer hashes about 100k entities per tick. Fine for a test oracle; it is also
a measure of how much work the parallel C++ server spreads over its threads.

### Hunting races with load

Some divergences only appeared when the machine was busy. Running the same 10-bot scenario with four
spinning cores next to it turned "rare" into "one in four", which made them findable:

1. **Channel chat** went through its own worker thread; under load a message landed a tick later and the
   bots, which react to chat, did something else. Deterministic mode drains the queue on the world thread.
2. **Spline ids**: every movement gets a number from a running per-thread counter. My own replay code
   visited units with pending movement in the order of an `unordered_set<Unit*>`, i.e. by memory
   address. ASLR is off, but under load other threads allocate at different moments and addresses shift.
   Random draws were already independent of that order (per-unit reseed); the counter was not. Units are
   now visited in GUID order. The spline-launch log in the packet dump showed it immediately: same 12,599
   launches, same thread, same tick, different order.
3. **A real bug, found by determinism**: with 1,000 bots under load, one bot's `SMSG_TUTORIAL_FLAGS`
   differed between runs. Its 32 bytes were a heap address. Only network sessions call
   `LoadTutorialsData`; headless bot sessions sent an uninitialised array. The oracle now zeroes it in the
   session constructor. The live server has the same bug (harmless for play, but it leaks memory contents).
4. **Two characters, one account**: the last one only appeared in about one loaded run in five. A bot
   account had two characters online; the per-tick update flush collects packets in an
   `unordered_map<Player*, UpdateData>` and sends in hash-of-address order, so the two characters' packets
   swapped. Found by logging a backtrace (`backtrace()` + `addr2line`, easy with ASLR off) for every update
   sent to that account. Deterministic mode sends in player GUID order.

Lesson for the Rust kernel: never let a pointer, hash or thread decide an order that reaches the wire. Every
one of these bugs was "iterate a container whose order is not part of the data".
5. **The red herring**: the last "load-dependent" divergence was not about load at all. Two rare creatures
   (Shleipnarr, Ursol'lok) sometimes spawned alive instead of dead. Their respawn times sit in the
   database as real timestamps from the night the snapshot was taken. At startup the server keeps a respawn
   time only if it is later than `World::m_gameTime` - which the singleton's constructor had filled with
   the real clock, before the virtual clock existed. Every time the wall clock passed one of those
   timestamps, runs before and after disagreed. The load test just happened to straddle those moments.
   Found with a field dump of every entity at first sight (health 0 vs 3016) and a backtrace on every
   respawn-time write for that GUID. Lesson: a static singleton built before `main` configures anything
   is a time leak waiting to happen; in Rust there are no life-before-main singletons, the clock is passed in.
6. **Visibility create order**: the last packet-order leak. When a player's view is refreshed, the server
   adds create blocks for "active" objects (ones that keep grids loaded) by walking `m_activeNonPlayers`,
   a `std::set<WorldObject*>` - address order again. Deterministic mode walks it in GUID order. Found with
   the same backtrace-per-packet tool, then a byte diff of the decompressed 17 KB packet (same 62 blocks,
   different order).
