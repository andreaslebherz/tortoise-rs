# Spell cast pipeline (M5 step 7)

Goal: players and creatures cast spells as `Spell.cpp` / `SpellEffects.cpp` do, so classes are playable and
creature AI (step 6) and procs can build on it. ~22k lines of C++; ported in slices, each playable and
checked before the next.

Order changed 2026-12-08: step 7 before step 6, because EventAI actions and aura procs both cast spells.

## C++ flow

`HandleCastSpellOpcode` (known active spell, not passive; targets from the packet; aura rank by target
level; looting released; stealth broken) -> `Spell::prepare` (in-progress check, power cost, `CheckCast`,
cast time, `SendSpellStart`, global cooldown, current-spell slot) -> `Spell::update` each tick (timer,
movement interrupt, target checks) -> `Spell::cast` (checks again, `FillTargetMap`, `TakePower`, cooldown,
`SendSpellGo`, immediate or delayed by `speed`) -> `DoAllEffectOnTarget` per target (hit result, effect
handlers, procs) -> `finish`.

## Slices

| | Content | Check |
|---|---|---|
| S1 | Data: SpellCastTimes, SpellRange, SpellRadius, SpellDuration DBC; `GetCastTime` with mods; `CalculatePowerCost`; cooldown store | L1 shim on cast times and power costs for all spells |
| S2 | Player cast state machine: CMSG_CAST_SPELL targets, CMSG_CANCEL_CAST, `CheckCast` subset (known, in progress, cooldown, GCD, power, range, LOS, target alive / hostile / facing), SMSG_SPELL_START / GO / CAST_RESULT / SPELL_COOLDOWN, cast timer, movement interrupt, power taken | probe casts vs C++ capture |
| S3 | `FillTargetMap` for the common implicit targets (self, target, party, area around caster/target/destination, cone, chain) | target sets vs C++ |
| S4 | Effects: school damage, weapon damage (+ normalized, percent), heal, apply aura on others, energize, trigger spell, interrupt; `SpellHitResult`, spell crit, damage/heal bonuses, damage and heal logs | L1 formula shim; probe fight with spells vs C++ |
| S5 | Next-swing spells (Heroic Strike, Cleave, Raptor Strike: `CURRENT_MELEE_SPELL`) | warrior probe |
| S6 | Runtime auras: durations, periodic ticks, expiry, CMSG_CANCEL_AURA, aura interrupt flags, absorb shields | aura timeline vs C++ |
| S7 | Regeneration: health, mana (five-second rule), rage decay, energy | regen curve vs C++ |
| S8 | Procs (`ProcDamageAndSpell` aura part, item combat spells, damage shields) | proc counts vs C++ |
| S9 | Creature casts (needed by EventAI in step 6) | creature cast capture vs C++ |

## Rules

- Formulas go into `tw-game` as pure functions with L1 shims (functions copied verbatim with
  `tools/oracle/extract_functions.py`, stub classes), like `melee_kat`.
- Random draws happen in C++ order; a draw whose effect is not ported yet is still drawn.
- The world (`mangosd-rs`) owns cast state per unit; `tw-game` owns the rules.
