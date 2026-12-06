# 2026-12-06 M3 started: game data reads bit for bit like the C++ server

## DBC files

`tw-data::dbc` reads the client database files with the format strings the C++ server uses; the list of
43 files and formats is generated from `DBCfmt.h` and `DBCStores.cpp` (`tools/codegen/dbc_formats.py`), so
it cannot drift from the reference.

Parity: `tools/oracle/dbc_dump.cpp`, built from the reference `DBCFileLoader`, digests every kept field of
every record. The Rust reader produces the same digests for all 43 files.

## Terrain tiles

`tw-data::terrain` reads the `.map` tiles (height in float, 16-bit or 8-bit steps; area; liquid) and
interpolates heights over the same triangles as `GridMap`.

Parity, and a trick worth showing in the talk: the C++ harness is **not retyped**. `tools/oracle/map_kat.sh`
cuts the class and the function bodies straight out of the reference `GridMap.h`/`GridMap.cpp` with `sed`,
wraps them with a stub logger and compiles them with `-ffp-contract=off`. So the test exercises the real
code text, and any later change in the reference is picked up by regenerating.

Result: 2,805 tiles, 1,000 seeded points each. 2,793 tiles give identical digests for height, liquid level,
area and terrain type (2.79 million queries, bit for bit); the same 12 tiles are rejected by both loaders
(they carry a valid file header but a broken section header, so the live server runs without terrain
there, too).

## Why bit for bit matters

Creature positions, line-of-sight and falling all start from these heights. A one-ulp difference becomes a
different packet a few ticks later and a replay diverges for a reason nobody can see. With the oracle
built without fused multiply-adds and Rust keeping the C++ operation order, the two are identical, which
the replay tests in M4 rely on.

## Collision geometry (vmaps)

`tw-data::vmap` ports the runtime side of the vmap code: the bounding interval hierarchy, model files,
spawn tiles, the G3D maths it relies on (Euler rotations, cofactor inverse, Woo's ray/box test), line of
sight and model height. ~800 lines of Rust against ~2,500 lines of C++ plus G3D.

Parity: `tools/oracle/vmap_kat.cpp` links the real `VMapManager2`, `MapTree`, `ModelInstance`,
`WorldModel` and `BIH` sources plus `libg3dlite` from the reference build and answers queries read from
stdin. The queries come from the Rust side (`vmap-queries`): eye-level points on real terrain up to 80
yards apart. 5,000 per continent; both continents match line for line, bit for bit.

Two bugs found by the harness on the way, both silent (no crash, just "everything is in sight"):

1. The model name in a spawn has no extension; the C++ loader appends `.vmo`. Without it no model loaded,
   and every sight line was clear.
2. The liquid chunk of a model group stores a size that does not match its content. The C++ reader ignores
   it and parses the fields; trusting the size misaligned 21 of 2,278 models (Booty Bay, Deadmines entrance,
   night elf houses, ...).

Coverage: random ground-level sight lines are mostly open (about 34 of 5,000 blocked per continent), so a
second set aims the queries inside and around building bounds: about 2,800 of 5,000 blocked and 2,500
model heights found per continent. All 20,000 queries match the C++ answers bit for bit.

## The server's random numbers are not quite MT19937

Porting `MTRand` (the per-thread generator behind `urand`, `irand`, `frand`) and checking it against 21,000
draws from the C++ header showed a mismatch after three numbers. The vMaNGOS copy writes the twist as
`uint32(-(int32)(loBit(s1) & 0x9908b0df))`: the minus is applied before the mask, so odd words are XORed
with all ones instead of the Mersenne Twister constant. It is still a usable generator, just not MT19937.
The Rust port keeps the quirk on purpose: compat-mode replays must draw exactly the numbers C++ draws.
