# Manual test protocol (real client)

Checks what the Rust server can do now, on the real 1.12 client. Updated with each slice. Version: 2026-12-11
(S8: procs and the proc scripts of all classes, items and specials; S8e part 1: aura apply/remove scripts).

## Setup

1. Build the current code (about 2-4 minutes; no output means success):
   ```
   cd ~/tortoise-wow/rs
   export PATH=$HOME/.cargo/bin:$PATH
   cargo build --release --bins
   ```
2. Start, stop or restart the Rust servers (realmd-rs on 3725, mangosd-rs on 8191) with the scripts in
   `~/tortoise-wow` (they work like the C++ ones; tmux session `tortoise-rs`, mangosd-rs in the right pane):
   ```
   ~/tortoise-wow/restart_rs_server.sh            # stop + start, attach
   ~/tortoise-wow/start_rs_server.sh --build      # build first, then start
   ~/tortoise-wow/start_rs_server.sh --trace      # log every proc and aura script in the pane
   ~/tortoise-wow/stop_rs_server.sh
   ```
   `--detach` starts without attaching. A realmd-rs already running elsewhere is kept. The servers have no shutdown
   handling yet: stop ends them at once, so log out first to keep your character's latest state. Manual way, if
   needed: `cd ~/tortoise-wow/oracle/run/mangosd-rs && ~/tortoise-wow/rs/target/release/mangosd-rs -c mangosd.conf`
   (it prints `listening on ...:8191` when ready).
3. Characters for class features are on account RSTEST2 (password rstest2), all 60: Silverseeker (mage, Arcane
   Power + Arcane Meditation 3), Thor (druid, Frenzied Regeneration), Vanor (priest, Resurgent Shield),
   Bubbstastic (paladin, Devotion Aura and the improved talent's aura 27850), Bimsy (warrior, Flurry). Creating
   characters is not ported yet (M6).
4. Log in as before (realm "Tortoise RS", account RSTEST).
5. If a test character died or is a ghost: `~/tortoise-wow/rs/tools/oracle/reset_test_char.sh <guid>`
   (Ragebot 2, Hinge 5, Blackforge 6, Lixxi 7, Bubbleboi 10; logged out). It also moves a character, e.g. Lixxi to
   the fields south of Goldshire (quiet, low mobs, good for Charge): `reset_test_char.sh 7 -9500 -50 57 0`.
6. Optional, for skill-ups (character must be logged out): lower Lixxi's dagger and defense skill.
   ```
   mysql --defaults-file=$HOME/.config/tortoise-rs/my.cnf -D twrs_char -e \
     "update character_skills set value=150 where guid=7 and skill=173; update character_skills set value=160 where guid=7 and skill=95"
   ```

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
| C16 | Power Word: Fortitude on yourself; right-click it off | Stamina in the character panel goes up at once (with Improved PW:F as the tooltip says), down again when removed; no relog needed (new 2026-12-11) |
| C17 | Mind Flay a mob, stand still | Channel bar for 3 s, 3 damage ticks, slow on the mob (new 2026-12-11) |
| C18 | Mind Flay, then move, jump or cast another spell mid-channel | Channel stops at once, no further ticks, the mob's slow ends |
| C19 | Mind Flay, then press Escape (or right-click the bar away) | Channel stops, no further ticks |
| C20 | Kill a mob, right-click the corpse | Loot window opens. If not: note the time; the server pane shows a `loot request` line for it |
| C21 | Psychic Scream (or a warlock's Fear) on a mob next to you, also a neutral (yellow) one | Mob runs away for the full duration, first straight away from you, then in short random runs; it does not hit you meanwhile; afterwards it comes back and fights (new 2026-12-11) |
| C22 | Arcane Explosion or Psychic Scream among neutral (yellow) mobs | They are hit too (area spells used to skip non-hostile mobs) |
| C23 | Let a mob hit you while casting Greater Heal (or Frostbolt, Shadow Bolt) | Cast bar jumps back a bit per hit (1 s, then 0.8, 0.6 ... down to 0.2 s), cast still finishes (new 2026-12-11) |
| C24 | Let a mob hit you while channelling Mind Flay (or Arcane Missiles, Drain Life) | Channel bar shortens per hit and you get fewer ticks |
| C25 | Rogue: Sinister Strike a mob three times | Three combo points show on the target frame (new 2026-12-11; combo points were never awarded before) |
| C26 | Rogue: Eviscerate or Rupture with 1 and with 5 combo points | Damage grows with the points as the tooltip says; Rupture ticks also add a share of attack power (TWoW script) |
| C27 | Rogue: Slice and Dice with 1 and with 5 combo points | Buff appears on you (was missing before 2026-12-11) and lasts longer with more points; Kidney Shot stun likewise longer |
| C28 | Druid: Rip with 1 and 5 combo points | Rip lasts 10 s with 1 point, 18 s with 5 (TWoW script) |
| C29 | Shaman with Earthen Bulwark and Rockbiter: build the shield, then take hits | Each hit is only partly absorbed (5/10/15 % per rank) until the shield is used up; the shield does not vanish after one hit |
| C30 | Fight mobs with poison/disease procs (e.g. Living Decay in EPL: Withered Touch; spiders' poisons) | The debuff ticks shadow/nature damage on you with combat log lines; it kills you if left alone (before 2026-12-11: no ticks, "not ported yet" in the log) |
| C31 | Pull one mob of a group standing close together (e.g. Skeletal Executioners in Western Plaguelands) | About 1.5 s later its neighbours of the same faction join the fight |
| C32 | Kite a mob more than 10 yards from its spawn past other mobs | Friendly mobs within its call-for-help range join while it chases you |
| C33 | Fight caster mobs (e.g. Dark Caster in EPL: Shadow Bolt, Shadow Word: Pain; Cursed Mage: Arcane Bolt) | Cast bar on the mob, it stands while casting, the bolt hits or is resisted, DoT ticks; the mob does not melee during a cast (new 2026-12-11: mobs never cast before) |
| C34 | Fight mobs with self buffs or heals (e.g. Vile Tutor's Shadow Shield) | The buff shows on the mob once and is not recast while it lasts |
| C35 | Stun a casting mob (Kidney Shot, Hammer of Justice, Charge stun) | The cast bar stops |
| C37 | Fight a mob next to a healer mob (e.g. Timbermaw Shaman, Storm Bay Oracle, Condemned Cleric) and get the fought mob under half health | The healer heals it (or itself when it is the injured one), if it has the mana |
| C38 | Pull a caster mob, let it drain its mana, then leave it alone (or evade) | In combat its mana comes back only a few points every 2 s; out of combat a third per 2 s. A damaged mob you leave alone refills a third of its health every 2 s |
| C39 | Look at spawns with several possible creatures (e.g. Timbermaw Shaman / Totemic, Felwood) after a few respawns | Name, model and behaviour match; targeting, attacking and looting work on every variant |
| C36 | Kick / Pummel / Shield Bash / Counterspell / Earth Shock a casting mob | Its cast bar stops ("interrupted"), and it does not cast spells of that school again for a few seconds |

Known missing: heals on other players, buffs on others, damage shields/absorbs (Power Word: Shield does nothing),
procs, wands, creature spells. Holy spells in Shadowform are refused ("can't do that while shapeshifted"), as in
1.12 and the C++ server: right-click Shadowform off first.

## E. Procs and spell scripts (new 2026-12-11)

Procs only fire for talents and items the character has; rows for talents a character lacks can be skipped.

| # | Do | Expect |
|---|---|---|
| E1 | Warrior with a shield (Ragebot), Defensive Stance, let a mob hit you | On blocks: rage goes up a bit (Shield Specialization, if talented) |
| E2 | Warrior, fight a mob for a while | After your crits: Flurry buff (if talented), your swings speed up for 3 swings |
| E3 | Warrior, let a mob crit you | Blood Craze or Enrage buff (if talented) |
| E4 | Warrior, kill a mob with Execute or other abilities | No error, nothing stuck on the bar (several warrior scripts run on these hits) |
| E5 | Priest (Hinge/Bubbleboi), heal yourself several times | No error; with matching talents extra effects (e.g. Inspiration-like buffs) |
| E6 | Warlock (Hexstrike), Shadow Bolt a mob until it crits | Shadow Vulnerability debuff on the mob (if talented) |
| E7 | Any class, fight 3-4 mobs in a row | Server stays up, no disconnect (every hit now asks all aura scripts) |

## F. Aura scripts on apply and removal (new 2026-12-11)

| # | Do | Expect |
|---|---|---|
| F1 | Blackforge (night elf): Shadowmeld out of combat, stand still | You fade into stealth |
| F2 | Right-click the Shadowmeld buff, cast it again | It ends, no error, works again; night elf rogue: Stealth after it still as good as before (the C++ server loses the racial stealth bonus here until relog; Rust keeps it) |
| F4 | Corbius (hunter): Aspect of the Cheetah, run; right-click it off | Noticeably faster while it is up, normal speed after (was: no speed change at all) |
| F5 | Warrior with Flurry talent (Bimsy 60, account RSTEST2): fight until Flurry procs | Flurry buff, faster swings for 3 swings, no error; Slam tooltip/cast a bit faster while it is up |
| F6 | Silverseeker (mage, Arcane Meditation 3), mana above 35 %: cast until mana is below 35 %, stop and stand | Mana regen while casting/after casting jumps up (3x the talent's percent) once you drop under the threshold; back to normal above it |
| F7 | Bubbstastic (paladin): Devotion Aura on, let a mob hit you, then off | No extra buff icon (45073 is a hidden passive, also in C++); with the aura up, physical hits a bit lower (-3 %) |
| F8 | Silverseeker: Arcane Power: cast it at full mana, then spam spells | Mana drops by 1 % of max every second on top of the casts (combat log shows the drain); if mana falls under 10 % while it is up you die (TWoW design, as on the C++ server) |
| F9 | Thor (druid) in Dire Bear Form, 10+ rage: Frenzied Regeneration | Each second up to 10 rage is used and you are healed (heal numbers in the combat log) |
| F10 | Vanor (priest): Power Word: Shield yourself, let a mob break it | When the shield breaks: Resurgence buff (more holy damage and healing) and a mana refund in the combat log |
| F3 | Any buff with a timer (Battle Shout, Inner Fire): let it run out | It disappears at 0, server stays up (scripts now run on expiry) |

Known missing in E/F: pets and demons (Felstone, Unleashed Potential, Eyes of the Beast do nothing), item procs
(weapons and trinkets come with item equipping), temporary weapon enchants (Rockbiter), extra attacks, creature
spells (Impending Doom), totems; aura scripts run at the end of the server tick instead of in the middle of the
aura change (no visible difference expected).

## D. Regression (anything)

| # | Do | Expect |
|---|---|---|
| D1 | Walk among creatures, aggro one, run away 60+ yards | It chases, then gives up and runs home |
| D2 | Kill a mob, loot it | Money and items looted, corpse decays |
| D3 | Die, release, run back, resurrect | Ghost speed, corpse reclaim works |

## Reporting

Per row: OK or what you saw instead (screenshot or combat log text helps). For odd movement or packets tell
me the character, time and rough place; I can stand next to you with the watch probe and record.
