# Manual test protocol (real client)

Checks what the Rust server can do now, on the real 1.12 client. Updated with each slice. Version: 2026-12-09
(commit 8112e8e: spell damage, DoTs, heals, regen, runtime auras, loot items, warrior abilities incl. Heroic Strike,
Overpower, Revenge, Execute, Charge).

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
   (Ragebot 2, Hinge 5, Lixxi 7, Bubbleboi 10; logged out). It also moves a character, e.g. Lixxi to the fields
   south of Goldshire (quiet, low mobs, good for Charge): `reset_test_char.sh 7 -9500 -50 57 0`.

## How to test

- Work through the rows you care about; you do not need all of them. Each row is one thing to do and what should
  happen. Report per row: **OK**, or what you saw instead (combat log text or a screenshot helps).
- Mobs that still fight a character when you log out keep fighting it when you log back in, so you may start in
  combat. Spells that need you out of combat (Charge) are then refused: move away until the combat icon is gone.
- Warrior abilities need the right stance: Overpower, Charge, Rend, Thunder Clap in Battle Stance; Revenge, Sunder,
  Taunt in Defensive; Intercept and Berserker Rage in Berserker. A wrong stance gives "Must be in ... Stance".
- Priests: Holy spells do not work in Shadowform (as in 1.12); right-click the Shadowform buff first.
- Things listed under "Known missing" are not bugs yet; no need to report them.
- If the server crashes or a client disconnects, note the time and what you just did; the server terminal shows
  the last messages.
- For odd movement (mobs in walls, rubber-banding), give character, time and place; I can watch with the probe.
- Wishes and ideas go in a separate list at the end of your report.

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
| B8 | Queue Heroic Strike during auto attack | Button stays lit until your next swing, which becomes the strike (damage in log, rage spent); not enough rage: "Not enough rage" |
| B9 | Rend a mob | Bleed debuff on the mob, ticks in the combat log |
| B10 | Thunder Clap among 2-3 mobs | All mobs near you take damage and get the debuff |
| B11 | Demoralizing Shout, Sunder Armor | Debuff on the mob; it hits you a bit softer (shout), your hits get stronger with Sunder stacks |
| B12 | Bloodrage | +10 rage at once, then 1 rage per second for 10 s; costs some health |
| B13 | Battle Shout | Buff on you, attack power goes up (character pane) |
| B14 | Abilities that miss, get dodged or parried | "Miss", "Dodge", "Parry" in combat log instead of damage |
| B15 | Battle Stance: after the mob dodges your swing, Overpower | Usable for 4 s after the dodge, otherwise "Invalid target" |
| B16 | Defensive Stance: Revenge after you dodge, parry or block | Usable for 4 s after it |
| B17 | Execute a mob under 20% health | Big hit that uses all your rage; above 20%: refused |
| B18 | Sunder Armor 5 times | Debuff stacks to 5, each cast refreshes its time |
| B19 | Out of combat, Charge a mob 8-25 yards away | You rush to it, +rage, mob stunned ~1 s, auto attack starts on arrival; in combat: refused |

Known missing: Intercept, Hamstring slowing the mob, Shield Block/Bash, stance procs, durability loss;
items cannot be moved, equipped or deleted yet.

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
| C9 | Power Word: Fortitude on yourself, Renew on yourself | Buff appears (stamina up); Renew heals every 3 s |
| C10 | Holy Nova / Arcane Explosion style spells near mobs | Every mob around you takes damage |
| C11 | Log out with buffs up, log back in | Buffs still there with the time they had left |
| C12 | Two characters online (second account or a friend), Flash Heal / Lesser Heal the other one | The other one's health goes up; heal shows in both combat logs |
| C13 | Power Word: Fortitude on the other character | Buff appears on the other one, stamina up there (not on you) |
| C14 | Smite / Mind Blast on the other character | Refused (invalid target): no PvP yet |
| C15 | Power Word: Shield yourself (or the other character), let a mob hit you | Hits show "absorbed", health stays until the shield breaks; the shield icon disappears when used up |

Known missing: heals on other players, buffs on others, damage shields/absorbs (Power Word: Shield does nothing),
procs, wands, creature spells. Holy spells in Shadowform are refused ("can't do that while shapeshifted"), as in
1.12 and the C++ server: right-click Shadowform off first.

## D. Regression (anything)

| # | Do | Expect |
|---|---|---|
| D1 | Walk among creatures, aggro one, run away 60+ yards | It chases, then gives up and runs home |
| D2 | Kill a mob, loot it | Money and items looted, corpse decays |
| D3 | Die, release, run back, resurrect | Ghost speed, corpse reclaim works |

## Reporting

Per row: OK or what you saw instead (screenshot or combat log text helps). For odd movement or packets tell
me the character, time and rough place; I can stand next to you with the watch probe and record.
