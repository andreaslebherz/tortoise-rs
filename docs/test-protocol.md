# Manual test protocol (real client)

Checks what the Rust server can do now, on the real 1.12 client. Updated with each slice. Version: 2026-12-08
(M5 step 5 done, step 7 slices S1 + S2).

## Setup

1. Restart the Rust world server with the current build (the one running on 8191 is from this morning):
   ```
   kill 266195            # or Ctrl+C in its terminal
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
| B1 | Auto attack a mob of your level | Rage bar fills on your hits and on hits you take (about 1-3 rage per hit at 60) |
| B2 | Watch combat text when the mob dodges or you get parried | Small rage gain also on your dodged swings |
| B3 | Keep fighting (Lixxi after setup step 3) | "Your skill in Daggers has increased to ..." and Defense skill-ups; values survive logout/login |
| B4 | Switch stances (Battle / Defensive / Berserker) | Stance bar changes, buff icon changes, 1 s global cooldown |
| B5 | Optional: fight an elemental mob (fire/frost hitting) | Combat log shows partial "(x resisted)" on some hits |

Known missing: rage does not decay out of combat; Heroic Strike, Rend and other abilities only use rage, no
effect yet; no daze; no durability loss.

## C. Spell casting (Hinge 41 or Bubbleboi 60, priest)

| # | Do | Expect |
|---|---|---|
| C1 | Cast Inner Fire | Instant, mana spent, buff appears with 10 min duration, global cooldown on the bar |
| C2 | Spam two instant spells | Second one fails with "Spell is not ready yet" during the global cooldown |
| C3 | Cast Smite on a mob (not in Shadowform) | 2.5 s cast bar, mana spent at the end; no damage yet (S4) |
| C4 | Start Smite, then move | Cast interrupted, "Interrupted" message, no mana spent |
| C5 | Smite a mob 50 yards away / behind a wall | "Out of range" / "Target not in line of sight" |
| C6 | In Shadowform, cast Smite | "Can't do that while shapeshifted" |
| C7 | Cast a self buff with a cooldown (for example Fade) | Works once, then "not ready" until the cooldown ends |

Known missing: no damage, heal or debuff on other units (S4), no mana regeneration (S7), buffs on targets
other than yourself do nothing, buffs do not expire on time yet (S6).

## D. Regression (anything)

| # | Do | Expect |
|---|---|---|
| D1 | Walk among creatures, aggro one, run away 60+ yards | It chases, then gives up and runs home |
| D2 | Kill a mob, loot it | Money looted, corpse decays |
| D3 | Die, release, run back, resurrect | Ghost speed, corpse reclaim works |

## Reporting

Per row: OK or what you saw instead (screenshot or combat log text helps). For odd movement or packets tell
me the character, time and rough place; I can stand next to you with the watch probe and record.
