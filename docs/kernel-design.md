# World kernel design (M4 draft)

Status: draft for M4. Decisions here are binding for content ports (M5-M8) because scripts and bots are
translated against the facade described below.

## Goals

1. Compat mode reproduces the C++ tick exactly (same update order, same random draws), so replay traces can
   be compared byte for byte with the oracle.
2. Perf mode runs the same game logic as a parallel batch pipeline and gives the same result on 1 or N
   threads (and on CPU or GPU backends).
3. Consumer hardware: 6-8 cores, one or two gaming GPUs, 16-32 GB RAM.

## Storage

- Entities live per map in a generational arena: `EntityId { index: u32, generation: u32 }`. The client
  still sees the 64-bit GUID; a map `Guid -> EntityId` is kept per map.
- Hot state is packed per field (structure of arrays), one table per entity kind (players, creatures,
  game objects, dynamic objects, corpses):
  position (x, y, z, o), cell id, flags, health, power, target, motion state, next-wake tick.
  About 64 bytes per unit; 100k units fit in L3.
- Update fields (what the client sees) are a flat `u32` array per entity plus a dirty bitmask, as in C++,
  because packet building and the trace digest both read them.
- Cold state (inventory, quest log, spell book, auras' extended data) in per-entity structs, touched only
  by the systems that need them.
- Cells keep dense `Vec<EntityId>` lists. Insertion order is preserved (compat mode needs it: the C++
  intrusive lists visit in insertion order).

## Ordering rule (from the M0 race hunt)

No order that reaches packets, random draws or counters may come from a pointer, a hash, a thread schedule
or an allocation. Containers that are iterated for output are keyed by GUID/EntityId or keep insertion
order; per-session outgoing data is built per observer and sent in observer GUID order. The oracle had five
violations of this (DB clock, chat thread, motion set, uninitialised tutorial flags, update flush map); the
Rust kernel enforces it by construction: no `HashMap`/`HashSet` iteration in tick code (lint), `Vec` or
`BTreeMap` only.

## Tick pipeline

| Phase | Reads | Writes | Parallel by | Compat mode |
|---|---|---|---|---|
| 1 input | session queues | intents | session | serial, account order |
| 2 think | snapshot of hot state | intents (per entity buffer) | entity chunk | serial, C++ order |
| 3 resolve | intents, world | world | region with halo | serial, C++ order |
| 4 motion | motion state, terrain | positions | entity chunk | serial, per-unit reseed |
| 5 spatial index | positions | cell lists, index | cell | serial |
| 6 visibility + packets | index, update fields | packets | observer | serial, GUID order |
| 7 persist | dirty rows | DB writer queue | async thread | inline |

Intents are applied in `(EntityId, sequence)` order inside a region, so the result does not depend on
which thread produced them. Random numbers come from a counter-based generator keyed by
`(seed, tick, entity GUID, draw index)`; order of evaluation does not change draws.

In compat mode the counter-based generator is replaced by a Mersenne Twister reseeded exactly where the
oracle reseeds (tick, phase, map, unit motion), so the draws match the C++ ones.

## Backends

A phase that is a pure batch function (`spatial index`, `visibility/aggro queries`, `ray casts`,
`bot scoring`, later `population agents`) implements:

```rust
trait Stage {
    type In;
    type Out;
    fn run_cpu(&self, input: &Self::In, out: &mut Self::Out);
    fn run_gpu(&self, input: &Self::In, out: &mut Self::Out) -> Option<()>; // None: not available
}
```

The CPU version is the reference; the GPU version must produce identical output (integer cell coordinates,
sorted results). Selection per stage by a startup benchmark at the expected batch size.

## Bots and population

See `bot-architecture.md`: characters live in a registry separate from map presence; passive bots are
a tick stage over a zone graph; no async runtime inside the tick.

## Facade for ported content

Content code (scripts, creature AI, bot strategies) calls methods on handles that mirror the C++ API it
was written against: `unit.health_pct()`, `unit.cast_spell(target, spell)`,
`map.select_nearest_target(..)`. In the think phase handles are read-only and writes become intents; in
the resolve phase they write directly. The list of facade methods is generated from the C++ call sites
(13.7k in TortoiseBots alone) so coverage can be tracked in the port ledger.

## Open points for M4

- Update packets above 100 bytes are compressed; compat traces compare decompressed contents (trace format v2).
- Other players see only the "visual" update fields (`Player::InitVisibleBits`); creates send every non-zero field.

- Exact C++ visiting order of cells around players and active objects (needed for compat mode), including
  how grids load and unload as players move.
- Which C++ containers' iteration order reaches packets (relocation lists, attacker sets): the oracle sorts
  some by GUID in deterministic mode; the Rust compat mode must use the same order.
