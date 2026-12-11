# M5, part 3: procs and the scripts behind them

Procs are the "when X happens, maybe do Y" layer: Flurry after a crit, Shield Specialization after a block,
Retaliation when struck. In the C++ server, each hit asks both units' auras whether they fire
(`IsTriggeredAtSpellProcEvent`), then runs a handler per aura type (`AuraProcHandler`, 227 entries). A few
spells need more than a table can say, so a spell script (`AuraScript::OnProc` / `OnCheckProc`, bound by
`spell_template.script_name`) answers first.

| Slice | Check | Result |
|---|---|---|
| S8a proc events (`spell_proc_event`, chances, masks) | L1 vs the C++ check, 4000 cases | 4000 / 4000 |
| S8b proc handlers (`HandleTriggers` + the handler table) | L1 vs the C++ handlers copied verbatim, 4000 cases | 4000 / 4000 |
| S8c procs in the world (swings, spell hits, misses) | live, Ragebot vs a mob on port 8192 | Defensive State and Shield Specialization fire |
| S8d spell scripts, warrior + priest (11 hooks) | L1 vs the C++ hooks copied verbatim, 3000 cases | 3000 / 3000, mutation-checked |
| S8d mage (10 hooks), with proc sequences | same harness, 6000 cases, some 2-9 procs in a row | 6000 / 6000, mutation-checked |
| S8d rogue (6 hooks) | same harness, 8000 cases | 8000 / 8000, mutation-checked |
| S8d druid (8 hooks) | same harness, 10000 cases, aura lists on the stub units | 10000 / 10000, mutation-checked |
| S8d hunter (12 hooks) | same harness, shaped cases for every hook | 10000 / 10000, 4 of 5 mutations caught |
| S8d paladin (19 hooks) | same harness, ms steps on the 500 ms edge | 10000 / 10000, 7 of 8 mutations caught |
| S8d shaman (15 hooks, two parts) | same harness, holder charges and weapon enchants on the stubs | 10000 / 10000, 11 of 11 mutations caught |
| S8d warlock (9 hooks) | same harness, pets and charms on the stubs | 10000 / 10000, 6 of 7 mutations caught (Hellfire's 13/15 vs 13/14 is a 0.06 % window) |
| S8d item, part 1 (19 hooks) | same harness, victim class and power type | 10000 / 10000, 11 of 12 mutations caught (the 12th cannot differ: a `uint32` times 0.1 never overflows `int32`) |
| S8d item, part 2 (2 hooks) | same harness, absorb/resist and a damage log on the stubs, 2-9 procs in a row | 10000 / 10000, 10 of 11 mutations caught (the 11th cannot differ: `<` vs `<=` both give 0 when equal) |
| S8d special (2 hooks) | same harness | 10000 / 10000, 3 of 5 mutations caught (one exact-roll edge, one multiply that is the same in signed and unsigned) |
| S8e aura apply hooks, part 1 (14 hooks) | same harness, new `hook=apply` mode with remove modes | 10000 / 10000, 16 of 16 mutations caught |
| S8e spell-mod hooks (Arcane Rupture, Magic Attunement, Flurry) | same harness, spell modifiers on the stubs | 10000 / 10000, 10 of 11 mutations caught |
| S8e stat hooks (Improved Water Shield regen, Ghost Wolf talent, Spirit Armor) | same harness, new `regen` hook kind | 10000 / 10000, 8 of 8 mutations caught |
| S8f periodic framework (`Aura::Update` timers, one tick loop for players and creatures, trigger spells) | live, Renew and Shadow Word: Pain on port 8192 | 4 ticks each, as before |
| S8f periodic scripts, part 1 (Arcane Meditation, Improved Devotion Aura, Calming River, 4 `OnAuraInit`) | same harness, new `init` and `periodic` hook kinds | 10000 / 10000, 8 of 8 mutations caught |
| S8f periodic scripts, part 2 (Arcane Power: mana drain + death under 10 %) | same harness, new `pamount` hook kind | 10000 / 10000, 4 of 4 mutations caught |
| S8f periodic damage hooks (Drain Soul's Soul Siphon, Curse of Doom) | same harness, `pdamage` / `afterdeal` hook kinds | 10000 / 10000, 5 of 6 mutations caught (the 6th hides behind a 1-in-10 roll) |
| S8f periodic trigger hooks (Frenzied Regeneration, Earthshatterer T3, Mana Tide) | same harness, `trigger` hook kind | 10000 / 10000, 4 of 4 mutations caught |
| S8f Spell Momentum passive (dummy tick while moving) | same harness | 10000 / 10000, 3 of 3 mutations caught |
| S8e Power Word: Shield Resurgence (shield-break apply hook) | same harness, custom casts print all base points | 10000 / 10000, 5 of 5 mutations caught |
| Live check of the periodic and apply scripts (Arcane Meditation, Arcane Power, Improved Devotion, Frenzied Regeneration, Resurgence) | probe on port 8192, level 60 characters of each class | all five work, after three fixes L1 could not see |
| Channels (Mind Flay bar, cancel on move, jump, new cast, Escape) | probe on port 8192 | bar, 3 ticks, cancel stops ticks |
| Creature fear and root (FearMovementGenerator, random navmesh points) | probe on port 8192, Psychic Scream | mob flees 8 s, then fights again |
| Cast and channel pushback | probe on port 8192, Greater Heal and Mind Flay under melee | delays 1000 + 800 ms; channel 3000 -> 1600 ms, 2 ticks |
| S8g AuraScript value hooks (9 scripts) | same harness, new `value` hook | 2000 / 2000 new cases, 10 of 10 mutations caught |
| Rogue combo points and finisher scaling | probe on port 8192, Garric | Rupture 100 per tick with 3 points |
| CalculateDuration (combo, Rip, caster mods) | probe, Garric | Slice and Dice 3 points 21750 ms |
| S8h AuraScript OnAbsorb (Earthen Bulwark) | same harness, `absorb` hook | 1000 / 1000 new cases, 5 of 5 mutations caught |
| Creature DoTs on players | probe, Garric vs Living Decay (`PROBE_FIGHT_ENTRY`) | Withered Touch 93 per 10 s |
| Creature assistance and call for help | probe, Garric vs Skeletal Executioners | 2 assistants after 1.5 s |
| S9 creature spell lists | probe, Garric vs Dark Caster | Shadow Bolt bars, SW:P ticks, Shadow Shield once |
| Friendly targets, creature regen | probe, Garric vs Timbermaw Shamans | heal at 49%, oracle OOM after 6 bolts |
| Interrupts and school lockout | probe `PROBE_REACT`, Kick vs Dark Caster | interrupted, next cast after 6.3 s |

Findings worth telling:

- **Handlers return intents, the world applies them.** A ported handler never touches the world; it returns
  `Cast`, `CastCustom`, `RemoveFromStack`, `RewardRage`... That made the handlers testable without a world and
  kept the borrow checker quiet: the world lends its auras, takes back a list, then acts.
- **"That feels like AI slop."** The user's reaction to the first cut of the script layer, and partly fair. The
  code was a real port, but it was one big file keyed by strings, not laid out like the C++, and only checked by
  unit tests whose expected values I had worked out myself. The fix: one Rust module per `spell_<class>.cpp`,
  one function per C++ struct, named after it; and the same proof the rest of the pipeline has.
- **Copying class members out of C++.** The scripts are structs with many hooks (apply, threat, cast) that
  drag in half the server. A 70-line Python tool keeps only `OnProc`, `OnCheckProc` and data members and
  drops the rest, so the original bodies compile against 200 lines of stub units. Book of Prayer remembers the
  last heal in a private member; the harness gets at it with `#define private public`. Ugly, and fine for a
  test harness.
- **Does the test bite?** It passed 3000 / 3000 at the first run, which is suspicious. Moving Execute's
  "20 % health" check from `<=` to `<` made 2 cases fail, so the generator does hit the edges.
- **Small things the comparison is good at:** unsigned vs signed arithmetic (`damage * 100 / armor` is
  `uint32` in C++), the search radius (5 yards, 8 for Whirlwind), whether a cast carries its source aura
  (Elune's Grace does not).
- **What the stubs cannot prove.** The world side (who counts as a nearby enemy, facing, crowd control) is
  answered by the stubs, not checked. Reading `UNIT_STAT_CAN_NOT_REACT` while writing the stub showed that the
  world forgot feign death.
- **Memory that outlives a proc.** Resonance Cascade counts its repeats in a function-local `static` map keyed
  by the caster. The harness cannot reset it, so each case gets a fresh caster GUID and plays a sequence of
  2-9 procs with the clock moving; the Rust side keeps the same memory in the world (`OwnerState`). Ignite
  instead edits the victim's existing aura (stack, amount, duration), which became a `StackAura` intent.
- **A green run proves nothing if the code never ran.** Druid passed 10000 / 10000 at once, but counting
  outcomes per hook showed Eclipse never succeeded and Carnage's bleed refresh never happened: random cases
  almost never line up a Ferocious Bite, combo points, a won roll and the owner's own Rake on the target. The
  generator now steers part of the cases into those paths; then two of three mutations that had slipped
  through were caught.
- **What the mutations cannot see.** Changing Improved Mend Pet's `amount <= roll` to `<` survives: the two
  differ only when the 0-99 roll equals the talent value exactly. Coverage numbers say the branch runs; they do
  not say every edge of it is pinned.
- **The fake can be wrong too.** Paladin's first diff was in the test, not the port: two tokens named the same
  spell, C++ kept the last one, the Rust fake kept whichever kind it loaded last. And the C++ harness had never
  given its third unit a GUID, which only mattered once a script cast "in the name of" that unit.
- **Two members, 33 bits.** Whispers of Aln stores accumulated damage and a "released" flag. The damage is
  `int32(damage * percent / 100)` with an unsigned product, so it can go negative, and the flag needs one more
  bit: the per-aura script state went from 32 to 64 bits.
- **Hooks that run "later".** C++ calls `OnAfterApply` in the middle of applying or removing an aura. The Rust
  aura code already reported every modifier change as an event for the stat system; scripted spells now also
  queue a script event with everything the hook reads (remove mode, remaining duration, stack, caster), because
  on removal the holder is gone by the time the hook runs. The world runs the queue at the end of the tick.
- **Faithfully copying a bug, then not.** The first live run of the apply hooks: Shadowmeld casts its helper
  21009 on apply and removes "every 21009" on cancel. Night elves already know 21009 as a passive, passives
  stack with themselves, so the cancel also strips the learned one, in C++ too, until relog. The port keeps the
  C++ steps (the L1 test still compares them 1:1) and the world puts a learned passive back afterwards; the
  deviation is written down.
- **Some hooks cannot wait.** Most apply hooks only ask the world to do something, so running them at the end of
  the tick is fine. Three scripts instead rewrite the spell modifier the aura just registered (Arcane Rupture
  narrows it to Arcane Missiles, Flurry swaps a cast-speed bonus for a Slam-only one). Those run inside the aura
  engine at the same point as in C++. Even the quirk survives: C++ sends the client the old mask first and
  changes it afterwards, so the client only sees the new mask when the aura goes.
- **A mutation that does not compile proves nothing.** One "survivor" was a typo in the mutation itself:
  nothing compiled, so no case printed a difference. The mutation runner now also counts compile errors.
- **Porting a cache away.** Half of the "stat" hooks only tell C++ to recompute its cached mana regen. The
  Rust server works regen out from the auras on every tick, so those hooks have nothing to do. Looking for where
  the speed hook should go showed a real gap instead: buffs a player cast on themselves (Ghost Wolf, Aspect of the
  Cheetah) never told the client its new speed. Now the world compares the speed it last sent with the current
  one every tick and sends a new one when they differ.
- **Two tick loops become one.** Players and creatures each had their own "count down, tick, expire" loop, each
  knowing only some aura types. The port now runs C++'s `Aura::Update` once, for every unit: the timer, the rule
  that drops missed ticks when the server stalls for more than a period, and the catch-up that pays an expired
  channel its remaining ticks. Trigger-spell auras and scripted dummy ticks came for free.
- **A hook that never fires.** Calming River sets a 5 s timer and casts a mana helper on each dummy tick. Its auras
  are spell modifiers, not dummies, and C++ only calls the dummy hook for dummy auras: the talent never did
  anything. The port does the same nothing, on purpose, and says so.
- **The harness leaked between cases.** Rank chains in the C++ harness live in a global map that no case cleared;
  the first case that needed ranks for several spells showed it. Each case now starts clean.
- **What a fake unit cannot be.** Soul Siphon counts the caster's afflictions per aura holder. The C++ harness makes
  one holder per listed aura, so two copies of Corruption from the same warlock counted twice there, once in Rust.
  A real server never holds both (the second replaces the first), so the generator stopped producing them.
- **A blind spot in the comparison.** The harness printed only the first base point of a scripted custom cast.
  Resurgence passes three (power, healing, mana refund), and swapping the refund for the power survived. Both
  sides now print the other two whenever one is set; the 10000 older cases still agree.
- **"Just create a mage, then."** I had parked five checks "for the user" because the test account had no mage,
  druid or priest (it had two priests). Running them live took an hour and found three bugs that 10000 passing
  cases did not: Resurgence never fired, because C++ looks a script up by the name it registers
  (`spell_priest_power_word_shield`) and the port by the C++ struct name (`..._aura`), and the harness used the
  struct name too; the world passed on only the first of a script's three base points; and a self cast that both
  restores mana and adds auras only restored mana. L1 proves the hook equals the C++ hook. Whether the world calls
  that hook, and does what it asks, only a live run shows.
- **Null is not zero.** C++ passes base points as pointers: null means "the spell's own value". The proc handler
  passes only non-zero ones, the scripts always pass the first. The port had folded both into `0`; now it keeps
  `None` and the harness prints `-` for null.
- **x86 has an opinion about overflow.** `int32(float)` above 2^31 is `INT32_MIN` on x86; Rust's `as`
  saturates to `INT32_MAX`. 7 of 6000 cases found it, all huge damage times a huge talent value.
- **Fear that found nobody.** The user reported that feared mobs did not run. Fear movement was indeed missing, but
  the first live test showed a second gap: Psychic Scream hit zero targets. C++ area spells take anything that is
  not friendly; the port took only units hostile by faction, so a neutral mob that was already fighting you was
  safe from every area spell.
- **The rogue who could not finish.** The value hook for Rupture passed L1 at once, so I went to see it live.
  Rupture would not cast: no combo points. Sinister Strike had never awarded any, and even with points the damage
  formula ignored them. Two missing lines of C++ semantics, invisible to every harness that feeds combo points in
  as a number. The live check exists for exactly this.
- **Seconds, not milliseconds.** The first creature spell list run had a Vile Tutor recasting its shield
  every 1.2 s. The table stores timers in seconds and the C++ loader multiplies by 1000, a line I had not
  read. The live probe caught it in the first minute; no formula harness would have.

Also this week: a Windows update rebooted the machine mid-session and killed the shell. Nothing was lost (the
work is committed per slice), but the dev servers needed a manual restart.
