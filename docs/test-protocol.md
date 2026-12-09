# Manual test protocol (real client)

Checks what the Rust server can do now, on the real 1.12 client. Updated with each slice. Version: 2026-12-08
evening (M5 step 5 done, step 7 S1 + S2, fixes from the first user test, S4 part 1, regen, runtime auras,
loot items).

## Setup

1. Restart the Rust world server with the current build (the one running on 8191 is older):
   ```
   # Ctrl+C in its terminal (pts/5), then:
   cd ~/tortoise-wow/oracle/run/mangosd-rs && ~/tortoise-wow/rs/target/release/mangosd-rs -c mangosd.conf
   ```
2. Log in as before (realm "Tortoise RS", account RSTEST).
3. Optional, for skill-ups (character must be logged out): lower Lixxi's dagger and defense skill.
   ```
   mysql --defaults-file=$HOME/.config/tortoise-rs/my.cnf -D twrs_char -e \
     "update character_skills set value=150 where guid=7 and skill=173; update character_skills set value=160 where guid=7 and skill=95"
   ```
4. If a test character died or is a ghost: `~/tortoise-wow/rs/tools/oracle/reset_test_char.sh <guid>`
   (Ragebot 2, Hinge 5, Lixxi 7, Bubbleboi 10; logged out).

## A. Login (any character)

| # | Do | Expect |
|---|---|---|
| A1 | Log in | Login swirl effect on your character (spell 836), buffs show with correct remaining time |

## B. Melee and rage (Ragebot 60 or Lixxi 35, warrior)

| # | Do | Expect |
|---|---|---|
| B1 | Auto attack a mob of your level | Rage bar fills on your hits and on hits you take |
| B2 | Leave combat, wait | Rage drops 1 per second (2 every 2 s); combat icon on your portrait goes away |
| B3 | Switch Battle / Defensive / Berserker | Stance button lights up on the bar, buff icon changes; rage above 0 is lost on each switch (unless Tactical Mastery) |
| B4 | In Defensive Stance cast Taunt; in Berserker try Taunt | Defensive: cast goes through (no taunt effect yet); Berserker: "Must be in Defensive Stance" (correct) |
| B5 | Let a mob hit you from behind (turn away) | Sometimes "Dazed" debuff for 4 s, you run at half speed, normal speed after it ends |
| B6 | Kill a mob, loot an item | Item lands in the backpack or a bag, "You receive loot: ..." in chat; still there after relog |
| B7 | Out of combat, damaged | Health regenerates every 2 s (faster sitting) |

Known missing: abilities (Heroic Strike, Rend, Sunder, Charge, shouts) only use rage; no durability loss; items
cannot be moved, equipped or deleted yet.

## C. Spell casting (Hinge 41 or Bubbleboi 60, priest)

| # | Do | Expect |
|---|---|---|
| C1 | Cast Inner Fire, right-click the buff | Buff appears with 10 min duration; right-click removes it |
| C2 | With Inner Fire up, cast a lower rank of it | "A more powerful spell is already active", no mana spent |
| C3 | Cast Mind Blast / Smite on a mob | Damage in the combat log (crits, partial resists possible), mob attacks you |
| C4 | Cast Shadow Word: Pain on a mob | Debuff on the mob's frame, damage every 3 s for 18 s, debuff disappears |
| C5 | Kill a mob with spells only | It dies, XP, loot |
| C6 | Out of Shadowform, Flash Heal / Lesser Heal yourself | Health goes up, heal (and crit) in the combat log |
| C7 | Cast a spell, then watch mana | No mana regen for 5 s after the cast, then it ticks every 2 s |
| C8 | Any buff or debuff on you | It disappears when its timer reaches 0 |

Known missing: heals on other players, buffs on others, damage shields/absorbs (Power Word: Shield does nothing),
procs, wands, creature spells.

## D. Regression (anything)

| # | Do | Expect |
|---|---|---|
| D1 | Walk among creatures, aggro one, run away 60+ yards | It chases, then gives up and runs home |
| D2 | Kill a mob, loot it | Money and items looted, corpse decays |
| D3 | Die, release, run back, resurrect | Ghost speed, corpse reclaim works |

## Reporting

Per row: OK or what you saw instead (screenshot or combat log text helps). For odd movement or packets tell
me the character, time and rough place; I can stand next to you with the watch probe and record.
