# Port status (handoff)

Read this first when resuming. Updated at every milestone step. Plan: https://claude.ai/artifact/23yAF3QrrMWWXSGBgRatAS
Rules: never touch `~/tortoise-wow/server` or the live `tw_*` DBs; C++ changes only in `~/tortoise-wow/oracle`
(branch `oracle`); the user commits; report only at milestone gates.
Bot architecture decided 2026-12-09: `docs/bot-architecture.md` (character registry + presence seam in M6,
instances as tick jobs in M7, BT + utility runner in M8, LLM bridge in M9, passive population in M11).

## Milestones

| | State | Next step |
|---|---|---|
| M0 deterministic oracle | DONE 2026-12-07. 8 fixes (DB clock, chat thread, real-clock threads, motion order, tutorial flags, update flush order, game time at load, active-object visibility order). Gate: 1000 bots 8/8 loaded identical, 1200-tick pair, 1 h apart, 10 and 0 bot pairs | - |
| M0b client recorder | not started | record inbound packets of real sessions with tick numbers, replay them into headless sessions |
| M1 realmd-rs | DONE 2026-12-07: real 1.12 client logged in through realmd-rs (port 3725, test DBs, live untouched); 200 C++ SRP6 vectors match | - |
| M2 protocol | opcodes (826), header crypt, framing; `world-probe` passes against the C++ oracle: realmd-rs login, encrypted world auth (build 5875 on the world socket), Turtle char create (+challengeMask u32), enter world, 321 packets/27 kinds in 8 s | packet capture + typed packet round-trips need the M0b recorder |
| M3 data | DBC (43 files), terrain (2805 tiles), vmaps (20k queries), header cipher: bit-identical to C++. mmaps: vendored vMaNGOS Detour (`detour-sys`, 64-bit poly refs), all 1434 continent tiles load, Brill path test. World-DB loaders moved to the system milestones (M5 creatures/spells, M6 items/quests), checked by replay parity there | mmap parity vs C++ PathFinder belongs to M5 (movement); M3 gate report |
| M4 kernel | design draft `docs/kernel-design.md`; done: `tw-kernel` arena + cell grid (C++ cell math, 1024 cells/side, axis swap), `tw-common::rng` MTRand port (vMaNGOS twist quirk, 21k draws equal), `tw-proto::update_fields` (generated, PLAYER_END 1282), `tw-testkit::digest` (trace hashes); char enum byte-identical with C++ (`enum-check`: 10 chars, 10 races, lvl 1-60 geared, 1659 bytes; test chars moved to RSTEST in twrs copy); `mangosd-rs` session layer: world socket auth (seed, proof, bans, build, OS), header crypt, GPL addon reply (anticheat fingerprint not ported), ping, 50 ms tick handling sessions in account order; probe via realmd-rs + mangosd-rs gets a char list byte-identical to C++ ; login packets from DB byte-identical with C++ (`login-check`: verify world, account data times, MOTD, rest start, bind point, tutorials, action buttons; capture `oracle/run/m4-login/capture.txt`) | login: INITIALIZE_FACTIONS (DBC), SETTIMESPEED (local-time bitfield). SMSG_INITIAL_SPELLS moved to M5: C++ sends 268 spells for Hexstrike, only 161 are in character_spell (rest: skill-line rewards, lower ranks, race/class defaults); its order is unordered_map order, compare as a set, Rust sends by spell id. Spell mods/proficiencies and player create block also M5/M6. Update block codec (`tw-proto::update_block`): `update-roundtrip` decodes and re-encodes all 2033 update packets of the oracle dumps (39k create, 1.5k values blocks) byte-identically; kernel field store (`tw-kernel::fields`: create/update values, player visible bits, float-as-int fields, `ViewRewrite` hook for per-viewer game-state rewrites): `create-check` on `oracle/run/m4-create` (oracle now writes `C` lines = fields at create-block build time for the dump account) rebuilds 1289/1307 C++ create blocks exactly; the 18 others differ only in dynamic flags (tap/loot), npc flags (trainer/flight) and GO quest dyn flags = ViewRewrite cases for M5/M6. M4 player (`tw-world::player`, DB + ChrRaces/ChrClasses/CreatureDisplayInfo/ModelData + display addon + xp table): `player-check 1 oracle/run/m4-login/capture.txt` = 64 fields equal to the C++ self block (explored zones, xp, model, health/power, bytes, coinage); differing/missing fields all belong to later systems (weapons attack times, PvP/combat unit flags, honor rank bytes, AFK/PvP player-flag reset, stats, skills, inventory, quest log, buyback, honor). mangosd-rs enters the world: CMSG_PLAYER_LOGIN sends the login packets + INITIAL_SPELLS (character_spell, id order) + SETTIMESPEED (UTC) + the self create block (CREATE_OBJECT2, flags 0x71); name query, query time, movement (position kept), instant logout. world-probe via realmd-rs + mangosd-rs: in world, 11 packets. Test chars: oracle runs restore the snapshot and reset them; move guids 2,29,10,6,1,70,3,5,7 back to account 199 (RSTEST) in twrs_char. Realm "Tortoise RS" (id 2, 127.0.0.1:8191) added to twrs_logon.realmlist (snapshot restores drop it). 2026-12-07: REAL CLIENT (1.12, Windows) logged in via realmd-rs + mangosd-rs (BindIP 0.0.0.0 in oracle/run/*-rs) and entered the world as Hexstrike; M1 gate also passed (realmd-rs on 3725, live untouched). Unhandled client opcodes seen: SET_ACTIVE_MOVER, MESSAGECHAT, TUTORIAL_FLAG, REQUEST_RAID_INFO, GMTICKET_GETTICKET, QUERY_NEXT_MAIL_TIME, BATTLEFIELD_STATUS, MEETINGSTONE_INFO, MOVE_TIME_SKIPPED, ZONEUPDATE, JOIN_CHANNEL, ITEM_QUERY_SINGLE. Post-login queries (raid info, GM ticket, mail time, meeting stone) byte-identical to C++; tutorials saved; position+zone saved at logout/disconnect. Creatures standing: `tw-world::creature` builder from creature/creature_template/creature_addon/equip/item/object_scaling/models; `creature-check` on m4-create: 411/468 creatures identical, 50 differ only in combat state or aura-set fields, 7 = chicken quest flag set by script (npc_chicken_cluck). Visibility as C++ (2D distance, range + both bounding radii, +1 grey, hidden: spirit service, EXTRA_INVISIBLE, phase quest not rewarded, waiting respawn, SPAWN_FLAG_NOT_VISIBLE); at Hexstrike's spot the same 66 creatures as C++, 37 blocks byte-identical, rest differ only in random draws (level 27, model 1) or a waypoint walker (RNG stream parity = M5). Creature query 27/27 = C++. Chat: say/yell/emote/whisper/channels (owner, mode change, announce, members in GUID order) 13/15 packets = C++; open: honor rank in channel messages (honor system), C++ runs opcodes in categories (PACKET_PROCESS_WORLD/MAP/CHANNEL/DB_QUERY...) at different points of the tick, so a burst of chat + joins from one client is answered in another order (kernel phase design, see docs/kernel-design.md). Self create block is CREATE_OBJECT (was CREATE_OBJECT2), turn rate 3.141594 (C++ constant, not PI). Players see players (pair pass each tick, same distance rule), movement relayed with server receive time (C++ UpdateTime), a player entering the world reaches others as CREATE_OBJECT2 (C++ Map::Add new-object window); two-probe test vs C++: same create kinds, same relay layout; other-player fields differ only in known later-system fields (health from stats, combat flag, AFK reset, rest byte). Not ported: C++ OnDisconnected heartbeat + linger in world after a socket drop. Second test account RSTEST2/rstest2 (id 200) with Rsbuddy (guid 1905, copy of Lira) in twrs (snapshot restores drop both). C++ oracle `serve` keeps running until `oracle.py stop NAME`: stop it before the next serve, else the new one cannot bind 8190 and probes hit the old process. Game objects standing (`tw-world::gameobject`): `gameobject-check` 252/252 C++ create blocks identical (rotation words from orientation in double as C++); visibility (2D + bounding, grey 10, large 200 / infinite 533 modifiers, isSpawned with respawn times, server-only, phase quest); GO query 531/531 = C++. Game events + pools (`tw-world::spawning`): event windows with leap days and content phase (Progression.ContentPhase 3; hard-coded events count inactive), pools incl. mother pools and *_template pools, own RNG for rolls; at Hexstrike 66/66 creatures, 14/15 GOs (1 = pool roll, 26 of 78 tropical wood trees). Item query: all 26,544 items = C++ (spell_mod creates spells missing from spell_template: ENABLE_INSERT_NEW_SPELLS; stackable 0 -> 1; unknown reputation faction -> 0). INITIALIZE_FACTIONS at login: 9/9 test characters byte-identical (faction table defaults by race/class mask, stored rows with visible/inactive/at-war rules; 64 announced, 69 written). Character creation moved to M6 (plan page updated): Player::Create needs InitStatsForLevel, default spells + skills, starting items with equip logic, SaveToDB into item/inventory tables. Plan page has an M4 status paragraph. Open for the M4 gate: (1) kernel: creatures/GOs/players in `tw-kernel` arena + cell grid, visibility as a cell query (today: per-map Vec scan in mangosd-rs), (2) one replayed scenario (login + move + chat) compared end to end, (3) L8: user walks among creatures (restart realm on 8191 with the new build; user's client was still connected to the old one). Kernel: `tw-kernel::spatial::SpatialIndex` (arena + cell grid, queries visit cells row by row, insertion order inside a cell); creature and GO visibility query cells (wide GOs: per-map list like C++ active objects); same sets as before. Scenario (login Hexstrike, chat script, one step; `capture-diff oracle/run/m4-scenario/cpp.txt rust.txt`): Rust sends 33 packets, 23 byte-identical to C++; the other 10: time-dependent (SETTIMESPEED, QUERY_TIME), stats/spell-dependent fields in update objects, INITIAL_SPELLS (M5), 3 chat packets (honor rank, C++ dispatch timing), char enum + VERIFY_WORLD one yard apart (test artifact: C++ saves a character some seconds after disconnect, after my position restore). C++ sends 115 more packets from M5/M6 systems: spell mods (67), proficiencies (7), pet spells, auras, spell start/go, creature motion (15 compressed moves, 8 spline speeds), friend/ignore lists, world states, weather, AI reaction. L8 2026-12-07: user walked among creatures with the real client, music plays, chat (say, yell, channels 1/3/4) works; NPC interaction and fall damage missing (M5/M6: gossip/vendor/quest handlers, CMSG_MOVE_FALL_LAND damage via combat). M4 DONE. Next: M5 |
| M5 combat and creatures | in progress. Step order: (1) spell store DONE 2026-12-07: `tw-game::spell` = spell_template + spell_mod/spell_effect_mod + hard-coded fixes + cached/internal flags; `spell-check` vs C++ dump (`oracle.py run NAME --tables` -> tables/spells.txt): 27934/27934 identical; `tw-db::CRow` reads columns like C++ Field (atol/atof); `tools/codegen/game_enums.py` -> `tw-game::defines` (1104 C++ enum constants). (2) spellbook + skills at login DONE (uncommitted until the user allows commits) 2026-12-07: `tw-game::spell_maps` (chains, learn skills/spells, skill line abilities, race/class info, talents) 17011/17011 lines = C++ (`spell-check <tables>`); `tw-game::spellbook` (AddSpell/RemoveSpell/SetSkill/trained skills+spells, talent points, default spells, LoadFromDB order); oracle writes `tables/players.txt` at the end of Player::LoadFromDB (spell map + all fields); `book-check <tables>` after `oracle.py restore`: 300 bot logins (m5-book, 300 bots), spell book 300/300 (75k entries incl. state), character points 300/300, skill fields 182/300 (rest only the bonus word = MOD_SKILL_TALENT auras, step 3). Open: INITIAL_SPELLS packet from the book, spell mods (67), proficiencies (7) need auras (step 3). (3) auras + stat system DONE 2026-12-07: `tw-game::aura` (holders, stacking, spell mods, shapeshift, aura states, packets), `tw-game::stats` (unit modifier groups, aura stat handlers, item bonuses, weapon-dependent mods, UpdateAllStats), `tw-world::login_state::LoadedPlayer` = Player::LoadFromDB in C++ order; `fields-check <tables>` (300 bot logins): 287/300 players with all 1282 fields equal (rest: druid form display/scale/attack time, mount display, honor fields, 7 aura holder gaps); `aura-check` 8011/8018 holders; `tw-common::stdorder` emulates libstdc++ unordered_map order (2000/2000 random cases vs g++ 13) for skill load order and m_spells (INITIAL_SPELLS order). mangosd-rs logs in through LoadedPlayer: vs fresh C++ capture (oracle/run/m5-login) INITIAL_SPELLS 268/268 same order, spell mods 67/67, proficiencies 7/7 byte-identical, self create block equal except capture artifacts (C++ was in combat) and honor. Not ported yet: earned-title awards, druid form visuals, IsNoStackSpellDueToSpell exception table, aura scripts. (4) creature stats/auras PARTLY DONE 2026-12-07: creature_addon/template auras through the aura engine (aura fields, aura state, form byte, stance power type); `creature-check` 435/468 identical, the rest is combat state (target, health, in-combat, rage) and one script (chicken npc flags) = step 5/M7. Snapshot restores drop realm 2 'Tortoise RS' (8191) and the RSTEST character moves: re-add realmlist id 2 and move guids 2,29,10,6,1,70,3,5,7 to account 199 after a restore (RSTEST2/Rsbuddy not recreated). (5) melee PLAYABLE 2026-12-07 (parity checks open): `tw-game::melee` (attack table, chances, damage roll, armor, crit/glancing/crushing/block, ATTACKERSTATEUPDATE), `tw-game::xp`; mangosd-rs `world_combat.rs`: CMSG_ATTACKSWING/STOP, swing timers, creature aggro + swing back + evade/leash 40 yd, creature death, corpse decay 60 s, respawn after spawntimesecsmin, kill XP with rested bonus, level up (saves level/xp, rebuilds the player through LoadedPlayer, SMSG_LEVELUP_INFO), values updates to viewers, CMSG_REPOP_REQUEST placeholder (stand up at 50% health). Probe `PROBE_FIGHT=1 world-probe ...`: warrior Lixxi 35 killed a level 29 mob, XP 165, level 36. Chase 2026-12-07: straight-line SMSG_MONSTER_MOVE to melee reach, stop in reach, leash 40 yd from spawn, run home on evade. Paths 2026-12-07: `tw-data::pathfind` = PathInfo port (poly corridor, smooth path, shortcut/incomplete/forced) over new Detour primitives in `detour-sys`; `tools/oracle/path_kat.sh` compiles PathFinder.cpp verbatim against stub headers: 500/500 spawn-to-spawn paths bit-identical (`tests/path_parity.rs`). `tw-data::terrain_info` = TerrainInfo/Map: grids, vmaps and mmap tiles loaded 3x3 around use, GetHeightStatic, static LOS, GetWalkHitPosition; liquid from ground tiles only (vmap liquid + LiquidType rules open). mangosd-rs chase = ChaseMovementGenerator (100 ms distance checks, target-moved/interrupt rules, GetRandomAttackPoint with attacker spread, path type rules, LOS stop), multi-point linear splines timed like MoveSpline, WriteLinearPath packet (80 point cap, C++ 3-point quirk kept), moves sent as SMSG_COMPRESSED_MOVES like MoveSplineInit::Launch (`tw-proto::moves`), stop splines take new ids, evade = HomeMovementGenerator (forced path + spawn facing, teleport when no path), melee reach = CanReachWithMeleeAutoAttack (2D + z limit, 1.33 offset). Probe `PROBE_KITE=15` (step back after 3 s): Rust 6 points/1877 ms vs C++ 5 points/2335 ms on the same mob (C++ creature had wandered), both end at z 11.8. Loot 2026-12-07: `tw-world::loot` = LootStore/LootTemplate (validity checks, groups explicit/equal, references with group refs, quest entries, uint16 condition ids as C++, team conditions only), rolls in C++ order (roll_chance_f vs rand_chance, group roll float, irand/urand), count + random property (item_enchantment_template, ItemRandomProperties.dbc), money with Rate.Drop.Money, FillNotNormalLootFor lists, LootView for the owner; mangosd-rs: loot made at the kill before XP, UNIT_DYNFLAG_LOOTABLE when loot_id or gold, CMSG_LOOT (DIDNT_KILL/TOO_FAR errors, GetMaxLootDistance, UNIT_FLAG_LOOTING), CMSG_LOOT_MONEY (coinage + save, LOOT_CLEAR_MONEY), CMSG_LOOT_RELEASE (looted corpse time = AllLootRemovedFromCorpse), Corpse.Decay.* by rank (was a flat 60 s). Probe kill + loot: Burly Goldbristle Boar gave 4 items of its 25-51% entries. Open in loot: item pickup (inventory storage, M6 items), quest drops (quest log), other conditions, group loot, tapped flags, LOOTABLE only for the looter (ViewRewrite), skinning, roll parity vs C++ (scenario). Death 2026-12-08 (step 8 pulled forward): mangosd-rs `world_death.rs` = KillPlayer (auras removed on death via the aura engine, release timer byte, reclaim-delay history from death_expire_time), release = BuildPlayerRepop (ghost/wisp self cast through tw-game::aura with runtime `sync_auras`, SMSG_SPELL_GO, forced run/swim speeds = UpdateSpeed incl. Death.Ghost.RunSpeed while a corpse, aura duration, corpse object CREATE_OBJECT2 with C++ fields, water walk, reclaim delay 30/60/120, cancel combat, always-stand byte), graveyard teleport after the client acks (RepopAtGraveyard, `tw-world::graveyard` = WorldSafeLocs.dbc + game_graveyard_zone multimap + facing; zone = client-reported), MSG_MOVE_TELEPORT_ACK both ways, MSG_CORPSE_QUERY, CMSG_RECLAIM_CORPSE (39 yd, delay), spirit healer gossip (menu from DB) -> SPIRIT_HEALER_CONFIRM -> ACTIVATE (resurrection sickness 15007 with level rule, teleport to the corpse's graveyard), auto release after 6 min, ghosts see spirit healers. Probe `PROBE_DIE=healer|1` (acks forced changes and teleports like a client) + new `update-dump` tool; vs C++ capture (oracle/run/death): spell go 2/2, aura durations 3/3, release speeds, water walk, cancel combat, gossip, corpse query byte-identical; resurrect speeds/teleport differ only in movement counters (C++ re-sends unacked changes), C++ sends no LAND_WALK in the capture window. Test-state lesson: C++ lingers a disconnected player and saves it later; stop the oracle before editing twrs_char; C++ deaths leave corpse rows, ghost flag, aura 8326 and death_expire_time. Rust instance configs got the C++ Death/Corpse/Rate.Drop keys. Open in death: corpse persistence (logout as ghost), bones, durability loss (items M6), corpses for late viewers, healer spell visuals (17251), instance graveyards. User test 2026-12-08 (8191): resurrection and corpse run OK; mobs stood still / glitched into walls when the player moved away. Fix: the 40 yd spawn leash (evade -> forced home path through terrain) replaced by C++ IsOutOfThreatArea (radius max(attack distance x 1.5, ThreatRadius 50) around the combat start for both units, leash extended by hits and every 5 s while the chaser stands, evade after 12 s without extension) and the 24 s unreachable-target evade; GetRandomAttackPoint aims at the target's position extrapolated 200 ms when it moves (ExtrapolateMovement, straight moves only). Probe PROBE_KITE_RUN (running kite): the mob follows 60 yd. PvE has no melee leeway in C++ (confirmed). Live recording 2026-12-08 (observer probe `PROBE_WATCH=x,y,z` as Bimsy on new test account RSTEST2/id 200 next to the user's Bubbleboi in Eastern Plaguelands; scratchpad tool splines.py decodes every SMSG_MONSTER_MOVE): (1) 3-point chase paths were sent with count 2 and no offset (I had copied a guard that the real C++ packets do not show: C++ captures always carry count - 1 offsets) -> client read past the packet, ooze sank into the ground; fixed. (2) the unreachable-target timer used a too short reach, so a mob fighting in melee range evaded after 24 s (skeleton jumping home); now CanReachWithMeleeAutoAttack. (3) proximity aggro (AggressorAI::MoveInLineOfSight): idle hostile creature (faction_template masks/lists), CanInitiateAttack flags, |dz| <= 3, within detection_range - level difference (>= 5), LOS -> AttackStart; probe: Living Decay aggroes a standing player at 10 yd. Open in movement: melee leeway for moving targets, collision height from model data (LOS uses 2.0), dynamic object LOS, swim/fly attack points, chase spread/back-off (DoSpreadIfNeeded), leash rules of C++, >80 point paths. User confirmed on the real client (port 8191, Ragebot): auto attack works, creatures hit back. Open: item pickup from loot (M6 items), MeleeDamageBonusDone/Taken auras, procs, L1 formula shim + combat scenario vs C++. Port 8191 instance must be restarted by the user (classifier blocks killing it while he plays). 2026-12-08: white-swing damage bonuses (`melee::bonus_done/bonus_taken`: damage-done vs creature type, AP-versus and attacker-bonus auras by attack time x weapon TOTAL_PCT, done-versus multiplier, flat/percent taken by school and melee/ranged, dampen-magic half rule), crit damage mods (CRIT_PERCENT_VERSUS x CRIT_DAMAGE_BONUS_TAKEN), school immunity (template mask + damage/school immunity auras; no rolls drawn), world boss GetLevelForTarget (target + WorldBossLevelDiff), all aura inputs from one `AuraMod` list (2836 left out of totals, 22780 ranged-only hit), creature auras kept in `Built.auras`, player creature type from form/race DBC; bugs fixed: NO_PARRY flag is 0x4 (was 0x1), ALWAYS_CRUSH 0x2000 was never set, parry tests creature type TOTEM (dodge/block test IsTotem). L1 `tools/oracle/melee_kat.sh` (functions copied verbatim by `extract_functions.py`, stub units) vs `tests/melee_parity.rs`: 3000/3000 generated swings bit-identical (hit info, outcome, damage, state, blocked, clean damage, 5 chances). Swing aftermath (`tw-game::swing`, AttackerStateUpdate order): weapon/defense skill training with its roll (UpdateCombatSkills, SkillGain.* config, skill field + crit/defense percentages, saved to character_skills at logout), rage from dealt/taken damage and 0.75 x clean damage on parry/dodge (RewardRage, Rate.Rage.Income), parry haste of both sides, durability-loss draws (effect waits for M6), daze roll from behind (Dazed aura 1604 waits for creature casts), SMSG_ATTACKERSTATEUPDATE after the damage and kill. Probe (Lixxi, test instance 8192): rage 0 -> 84 over a fight, dagger 150 -> 162, defense 160 -> 161 saved. Magic resist of elemental melee (`melee::spell_resist_chance`, `roll_resist_multiplier`: innate level resists, holy never, one urand per magic hit, negative resistance = vulnerability, which C++ also applies to physical swings against negative armor) in L1: 3000/3000 incl. 83 partial resists. Combat scenario vs C++ 2026-12-08 (`oracle/run/m5-fight/{cpp,rust}.txt`: Lixxi vs Bristlewhisker Overseer, same spawn, same start spot via `tools/oracle/reset_test_char.sh 7 -7217.04 75.959 52.7026 0`, C++ `serve --no-restore`, Rust test instance 8192): same packet layout (55-byte state updates), player swing period equal (C++ 1600 ms + tick jitter), parry haste seen on the Rust side; rage: every C++ self rage update reproduced by `reward_rage` (hits dealt, taken, 0.75 x clean on dodge) except +5 on each block = Shield Specialization proc (step 7); all 28 Rust rage updates consistent. Differences that belong to step 6: C++ creature casts from its EventAI spell list (spell_list_id 62140: a haste aura sets attack time 2000 -> 1538, cast pauses of ~4.8 s), a second creature joins (assist). Kernel phase: C++ builds the create block after proximity aggro (target + in-combat flag + UPDATEFLAG 0x04 at create), Rust one tick earlier. STEP 5 DONE. Not yet: absorb auras (need casts), aura procs (need the cast pipeline), item combat spells, damage shields, rage decay (regen, step 7). (6) creature AI: aggro, threat, chase (Detour parity), evade, respawn, loot, EventAI. (7) spell cast pipeline, effects, periodic auras, regen, cooldowns. (8) death, corpse, spirit healer, fall damage. (9) creature motion, parallel motion phase (L5). (10) pets. Gate: combat scenarios vs C++, L7, L8 fight/level/die/respawn | step 7 spell pipeline (order changed: casts before creature AI, `docs/spell-pipeline.md`): S1 data + cast time/power cost DONE (`tw-game::cast`); S2 player casts PLAYABLE (`world_cast.rs`: CMSG_CAST_SPELL/CANCEL_CAST, CheckCast subset incl. GetErrorAtShapeshiftedCast, range, LOS, power, cooldowns + GCD, SPELL_START/GO/CAST_RESULT/FAILED_OTHER, movement interrupt, power taken, self-aura spells through the aura engine, LOGINEFFECT 836 at login); probe `PROBE_CAST="1006,6060@target"` as Hinge vs C++ (`oracle/run/m5-cast`): Inner Fire START/RESULT/GO/duration byte-identical, Smite refused with NOT_SHAPESHIFT on both (Shadowform). Next S3/S4: targets and effects. S4 plan (C++ draw order): at cast, per target in `AddUnitTarget`: `IsSpellCrit` roll (if `CanCrit`), then `SpellHitResult` roll; at the effect: `CalculateSpellDamage` dice (`irand`; extend `UnitAuras::effect_value` with the roll), then in `DoAllEffectOnTarget`: `CalculateSpellDamage(damageInfo)` = SpellDamageBonusDone/Taken + crit bonus, `CalculateAbsorbResistBlock` (resist roll; binary spells none), SMSG_SPELLNONMELEEDAMAGELOG, procs, `DealSpellDamage`; misses: AttackedBy + threat + combat. Formulas into `tw-game` with an L1 shim like melee_kat (IsSpellCrit, MagicSpellHitResult, SpellDamageBonusDone/Taken, SpellCriticalDamageBonus). | User test 2026-12-08 evening (Ragebot/Hinge on 8191) fixed: stance switch (form byte now set on runtime aura changes, `sync_auras`), stance rage cap (Tactical Mastery class scripts 831-835), runtime aura upkeep `world_auras.rs` (durations count down and expire, CMSG_CANCEL_AURA, player UNIT_FLAG_IN_COMBAT, S7 regen: health/rage decay/energy/mana with five-second rule, Rate.Health/Mana/Rage.Loss/Energy), lower rank of an active buff bounces with AURA_BOUNCED (deliberate deviation: C++ only does it for POWERFUL_CHAIN groups and silently eats the mana), daze from behind applies 1604 with slowed speeds (`speeds` honours MOD_DECREASE_SPEED). S4 part 1 (`tw-game::spell_damage`, `world_spell.rs`): IsSpellCrit (player spell crit from intellect), SpellHitResult (evade, immune, MagicSpellHitResult incl. binary spells and the Turtle 33% floor), GetCastTimeForBonus, SpellBonusWithCoeffs (DOT factor), SpellDamageBonusDone/Taken, crit bonus, partial resist (DoTs x0.1), missile delay by speed, SMSG_SPELLNONMELEEDAMAGELOG, aggro and kills; harmful target auras on creatures (`UnitAuras::add_from_caster`, DoT amount with caster DOT bonus), periodic damage ticks (SMSG_PERIODICAURALOG) and creature aura expiry; self heals (heal done/taken, crit, SMSG_SPELLHEALLOG). Probe: Mind Blast 425, SW:P 94/tick, Flash Heal crit 1282. M6 start `world_items.rs`: item/bag create blocks at login (CREATE_OBJECT, C++ order), CMSG_AUTOSTORE_LOOT_ITEM (partial stacks, backpack, plain bags), SMSG_LOOT_REMOVED, SMSG_ITEM_PUSH_RESULT, item_instance/character_inventory rows at once; probe loots 1708 into bag 19. Not yet: L1 shim for the spell formulas, MeleeSpellHitResult (melee-class spells always hit), heals/buffs on others, absorbs, procs, S5 next-swing abilities, creature spells, aura save at logout, equip/move items. Commits blocked by the auto-mode classifier on 2026-12-08: work is uncommitted in the tree. 2026-12-09 (commits 41384a0..): S5 next-swing spells (melee slot cast by the main-hand swing), MeleeSpellHitResult, EffectWeaponDmg (normalized speeds, percent), melee-class spell bonuses; self buffs incl. party/friendly targets, self energize and self-triggered spells, player periodic heal/energize ticks; area spells around the caster (enemies in radius, both-way hostility); aura save at logout (+logout_time); creature stats under debuffs (armor/resists, AP damage, melee haste; restored when the last one goes, cleared at death); runtime stacking (SetStackAmount); Overpower mark (combo points on dodge, 4 s) and AURA_STATE_DEFENSE (Revenge); Execute (20647 with rage bonus, HEALTHLESS_20 target state); Charge (path to hitbox, player spline at 24 y/s, swing delay, auto attack on arrival, stun trigger on the creature, non-combat check); creature stun skips chase and swing. Probe options PROBE_FIGHT_CAST, PROBE_CAST_DIST. Shadowform keeps refusing Holy spells (C++ and 1.12 behaviour). 2026-12-09: L1 spell formula shim `tools/oracle/spell_kat.sh` (functions copied verbatim from Object.cpp, Unit.cpp, SpellEntry.cpp, Player.cpp, StatSystem.cpp against the real SpellDefines/SpellAuraDefines/SpellClassMask/DBCEnums headers; cases `tools/oracle/spell_cases.py <core>`) vs `tests/spell_parity.rs`: 3000/3000 bit-identical (magic hit chance, hit roll, crit roll, damage done/taken direct and DoT, crit damage, heal done/taken, cast time for bonus, max ticks, default coefficients). Fixes it forced: bonus coefficient used the hasted cast time (C++ GetCastTime(nullptr): rank 0, no haste); creature casters got cast time 0; GetAuraMaxTicks (duration 0 -> 1, 30 s cap, only periodic damage/heal/leech effects, unsigned division); channels with endless duration; binary-spell resist without innate level resists; taken-part spell mods belong to the victim (C++ asks `this`); x86 float->int overflow results; Ignite and IGNORE_DAMAGE_TAKEN_MODIFIERS skips; seal weapon-school auras; Seal of Command coefficients; healing of spirit/armor auras; passive NONE heals; dead victims not rolled. API: `SpellTiming` (cast, duration) separate from `CasterExtra` (class, spell mods); intellect/spirit/dead on `Combatant`. Class script overrides added (same day, 4000/4000 incl. 71 effective cases): Planning Ahead 5066 (unless dummy 51578), Trap Mastery 5067, Improved Moonfire 4555, Increased Shock/Lightning Damage 4418/4554, Increased Rejuvenation Healing 4415, Increased Lesser Healing Wave 3736, Spiritual Healing/Healing Light 5069, Empowered Recovery 5065 (target has Renew); `AuraMod` carries family, family flags and affect mask (`aura_mods(auras, data)`), dummy and periodic heal auras are collected too. Still not in the formulas: Untamed Trapper 5068 and SPELL_CUSTOM_BONUS_COEFF_USES_AP (need attack power on `Combatant`), Shatter (frozen state), totems/pets, aura scripts, Blessing of Light, attack-power coefficients (SPELL_CUSTOM_BONUS_COEFF_USES_AP), stacks, the seal weapon-requirement test, creature intellect/spirit.

## Resume point (2026-12-09)

Last commit `36be000` (not pushed; push at gates). Uncommitted (classifier blocked commits 2026-12-09): bot architecture record, L1 spell shim + fixes. M5 step 7 (spell pipeline) is the active
work, driven by the user's in-game tests: `docs/test-protocol.md` lists what to try (rows B1-B19 warrior, C1-C11
priest); the user reports per row and I fix. Code map of the runtime parts in `crates/mangosd-rs/src`:
`world_cast.rs` (prepare/cast, CheckCast subset, next-swing slot, self buffs, Execute/Charge dispatch),
`world_spell.rs` (hit rolls, damage/heal/energize, missile delay, creature auras and DoT ticks, creature stats
under debuffs, area targets), `world_auras.rs` (player aura durations, periodic heal/energize, regen, combat flag,
reactive timers, cancel aura), `world_items.rs` (item objects, loot pickup), `world_combat.rs` (melee, chase,
charge spline, combo points). Formulas in `tw-game::spell_damage`. Done 2026-12-09: L1 spell shim (3000 -> 4000 cases
incl. class scripts), heals/buffs on other players (`heal_player`, `buff_player`; in-game rows C12-C14 untested;
harmful spells on players refused, no PvP; caster duration spell mods on others' buffs not applied). Absorbs DONE 2026-12-09:
`UnitAuras::absorb_damage` (school absorb part of CalculateDamageAbsorbAndResist: holder order, charges, shield
break removal), `sd::absorb_bonus` (HandleSchoolAbsorb: PW:S 10% +healing, wards 10% +spell damage, level penalty),
creature swings on players (`SwingResult::absorb`, HITINFO_ABSORB, log field); probe `PROBE_FIGHT_SELF=6066` as Hinge:
394 shield soaked 84+74+84+81+71, then broke. Open in absorbs: Weakened Soul (recast allowed), caster spell mods on
the shield amount, mana shield, split damage, spell damage on players (no creature casts yet). Procs (S8), planned 2026-12-09 in three parts. S8a DONE 2026-12-09: `tw-game::proc_event` (ProcEvents loader with
rank fill in GameData.procs, `can_trigger_by`, `is_triggered` with `ProcOwner`/`ProcQuery`), proc enums in defines
(proc_flag, proc_ex); L1 `tools/oracle/proc_kat.sh` + `proc_cases.py` vs `tests/proc_parity.rs`: 4000/4000 (366 ok,
576 roll failed, rest failed at the various checks). Gaps: aura scripts' OnCheckProc, Wrath of Cenarius 25906, Frosty
Zap 24392; loader parity vs a C++ table dump not done (no oracle dump of mSpellProcEventMap yet). Was:
S8a data + decision: load `spell_proc_event` (procFlags, procEx, family masks, ppmRate, customChance, cooldown), port
`SpellMgr::IsSpellProcEventCanTriggeredBy` and `Unit::IsTriggeredAtSpellProcEvent`
(oracle/core/src/game/UnitAuraProcHandler.cpp:274: Flurry/Blind/Wrath of Cenarius/Fear Ward special cases, KILL needs
honor/XP target, no self-proc except periodic, weapon/shield equip test, NOT_A_PROC/CAN_PROC_FROM_PROCS, outdoors,
ONLY_PROC_ON_CASTER, chance = procChance or customChance, PPM from attack time, chance spell mods, roll) as a pure
function with an L1 shim like spell_kat. S8b DONE 2026-12-11: `tw-game::proc_handler` (`handle_holder` =
`Unit::HandleTriggers` for one holder: per-effect family mask / `Aura::CanProcFrom` gate, HEALTHLESS_20 target state,
handler table by aura type, charge drop; handlers return `ProcAction` intents: cast, custom cast, triggered damage,
remove aura, unstack, rage, cooldown, add-to-current-spell, despawn) = 4000/4000 vs verbatim C++ (`trigger_kat.sh`,
`tests/trigger_parity.rs`); found: id special cases only for SPELLFAMILY_GENERIC auras, null victim falls back to
positivity targeting, Holy Nova test is flags only. Not ported: aura scripts `OnProc` (80 class procs in
scripts/spells/*.cpp = S8d), Viscidus Freeze (boss), SPELLMOD_PROC_COOLDOWN (caller applies). S8c DONE 2026-12-11:
`mangosd-rs/src/world_proc.rs` = `ProcDamageAndSpell` (attacker then victim holders in spell id order, sitting victim
loses crit on white hits, PROC_COOLDOWN_ON_FAILURE, spell-mod charge holders skipped, `HandleTriggers` with charge
drop and removal of spent holders, sync of fields/stats); wired into player and creature white swings (before the
damage) and player spell hits on creatures (miss, aura-only with amount 1 for DoT/HoT/absorb, damage with
TAKEN_ANY_DAMAGE); `proc_event::{spell_can_trigger, spell_proc_masks, spell_proc_ex}` = PrepareDataForTriggerSystem /
CreateProcExtendMask (not L1-checked yet). Actions: player self casts (aura, heal, energize), player casts on
creatures (own hit roll + SPELL_GO), triggered damage (PendingHit.trigger_eff, no procs), aura removal/unstack, rage,
cooldowns (creatures in World.creature_proc_cooldowns), despawn; creature casts and player-to-player casts are
logged once (S9). Live (8192, `TWRS_TRACE_PROCS=1`): Ragebot hit -> Defensive State 5301 casts 5302; block ->
Shield Specialization 12727 casts 23602. Open: procs on heals and buffs on players, periodic ticks, kill procs, the
weapon skill/aura state part runs before the aura part for creature attackers (C++: after the attacker's auras),
outdoors always true, no extra attacks. S8d RUNNING 2026-12-11: `spell_template.script_name` loaded
(`SpellEntry.script_name`); scripts/spells hooks ported to `tw-game/src/scripts/spells/{warrior,priest}.rs` (one
module per spell_<class>.cpp, one fn per C++ struct), dispatched by script name in `scripts/spells/mod.rs`:
`on_proc` before the aura type handler, `on_check_proc` in `proc_event::is_triggered_scripted` (after the
Flurry/Blind checks as in C++; `Holder.script_state` = per-holder script members). Unit queries through the
`ProcWorld` trait (mangosd-rs `WorldView`). L1: tests/proc_script_parity.rs 3000/3000 vs the verbatim C++ hooks
(tools/oracle/script_kat.sh, extract_hooks.py copies OnProc/OnCheckProc out of the structs; mutation-checked).
Done: warrior (Flurry, Blood Drinker, Sweeping/Adrift Strikes, Retaliation), priest (Inspiration and Book of
Prayer checks; Book of Prayer, Vampiric Embrace, Shadowguard, Blessed Recovery, Elune's Grace), mage (Flash Freeze
check; Magic Absorption, Master of Elements, Ignite, Combustion, Resonance Cascade, Arcane Instability, Improved
Blizzard, Icicles root), rogue (Setup check with chance mod + roll; Blade Flurry, Clean Escape, Honor Among
Thieves on the aura's caster with `UnitCooldown`, Improved Ambush, Setup; Shadow of Death fails until its apply
hook is ported), druid (Aessina's Bloom check; Aessina's Bloom, Balance of All Things, Carnage, Cenarion
Blessing, Eclipse, Primal Fury, Thorns explosion; `ProcWorld::unit_auras` = `GetAurasByType` source, `RefreshAura`
intent; lowest-HP friend = players only; `RefreshAura` sends no duration update yet), hunter (checks: Coordinated Assault, Experimental Ammunition,
Improved Primal Aspects, Lock and Load, Piercing Shots, Swift Aspects; procs: Experimental Ammunition rotation
in `Holder::script_state` via `HolderState`, Improved Mend Pet, Improved Primal Aspects `Heal`, Lock and Load
`ClearCooldown`, Piercing Shots ticks from `spell_duration`, Swift Aspects; `ProcQuery.att`; Heal of creature
owners not applied), paladin (13 hooks: Blessed Strikes Holy Shock reset, Conviction seal rolls, Daybreak,
Eye for an Eye, Illumination, Improved Lay on Hands, Judgement of Light/Wisdom, Repent 500 ms gate in holder state,
Repentance, Righteous Defense, Sanctified Command, Seal of Righteousness with weapon speed and spell power,
Shield Specialization; new intents `CastAs` (original caster not modelled in the world yet), `Energize`,
`ItemCombatSpell` (no-op until M6 items)), shaman part 1 (Earth/Water Shield shell, Elemental Focus, Lightning
Shield cast by its near caster, Lightning Speed, Stormstrike, Tidal Surge base-cost refund; "remove by cancel" is a
plain removal), shaman part 2 (Call of Earth and Undertow edit shield charges: `SetCharges`, `DropCharge`,
`RemoveHolder`; Elemental Weapons builds Earthen Bulwark via `SetAuraAmount`; Rockbiter needs temp enchantments,
which the world lacks until M6, so it never procs live; `IsValidAttackTarget` = alive + hostile faction),
warlock (Cheat Death 20 % window, Consequences, Felstone heals owner and demon, Pyroclasm, Shadow Vulnerability,
Unleashed Potential; no pets or charms in the world yet, so the demon parts are idle live),
item part 1 (19 hooks: Dreamwalker/T3 set procs, class-role buffs, mana refunds, Trifang Shredders, Loop of Infused
Renewal; extra attacks are not modelled, so Unrelenting Strikes never passes its check live)),
item part 2 (Impending Doom returns a `SpellDamage` intent, reported until creature spell damage lands in S9;
Whispers of Aln keeps accumulated damage and the released flag in a now 64-bit `script_state`; its release on
expiry is an OnAfterApply hook, not ported yet), special (Freezing Cold, Vampirism via a silent `ModifyHealth`).
All proc hooks of the spell script files are ported (no proc hooks in spells_turtle.cpp).
S8e aura apply hooks, part 1 (14 `OnBeforeApply`/`OnAfterApply` hooks: Efflorescence, Moonclaw, Eyes of the Beast,
Endless Bond, Whispers of Aln release on expiry, Discombobulate, Icicles, Improved Devotion Aura, Elemental Weapons
Frostbrand, Shadowmeld, Dust of Disappearance, Wisdom of the Makaru, Frostfire, taming quest credit). `UnitAuras`
now tracks `AuraRemoveMode` (stack, cancel, death, shield break, expire) and queues a `ScriptEvent` per modifier
change of a scripted spell; the world runs the hooks at the end of each tick (`run_aura_scripts`, C++ runs them
inline) and applies their intents (`RemoveAuras` with unit/caster/mode, `RemoveAuraType`, `DealHeal`). L1 mode
`hook=apply` runs the verbatim C++ hooks. Live (8192, Blackforge): Shadowmeld's hook casts 21009 on apply and
removes it on cancel (remove mode 2); C++ stacks a second 21009 next to the learned passive (passives stack with themselves) and the cancel removes
both, so a night elf loses the learned stealth level until relog; Rust keeps the stacking but puts a learned
passive back when a script removal leaves no holder of it (deliberate deviation, live-checked). S8e part 2a (spell-mod hooks, inline in the aura engine because C++ edits the mods inside
`ApplyModifier`): Arcane Rupture buff (mask to Arcane Missiles + extra damage mod with the holder's int16 charges,
`Aura.extra_mods` dropped before the aura's own mod), Magic Attunement (mask), Flurry (cast speed change undone,
Slam gets a flat cast-time mod from `GetCastTime(nullptr)`, state = the reduction); L1 hook=apply 10000/10000, 10
of 11 mutations caught (Slam <= 0 vs < 0 is equivalent); live: Bimsy's Flurry adds and drops the Slam mod. Spell
mod charges are not used up by casts yet. S8e part 2b: Improved Water Shield `OnManaRegenCalculate` (new L1 hook kind `regen`, floats compared as
bits) in the per-tick mana regen, Ghost Wolf talent (2645 effect 1 recalculated inline), Spirit Armor (Turtle
shield-armor term in `update_armor`, recalc on its auras); L1 10000/10000, 8 of 8 mutations caught. Arcane Power
and Water Shield `OnAfterApply` only call `UpdateManaRegen`: Rust derives regen from the auras every tick (no
cache), so nothing to port. Self-cast speed auras (Ghost Wolf, Aspect of the Cheetah, Sprint) never sent forced
speeds; the world now resends run+swim speeds whenever they differ from the last sent ones (live: Cheetah 9.1 on
cast, 7.0 on cancel; C++ sends only the run speed for these). Brilliance Aura (45408, deprecated) waits for the
periodic hooks. S8f periodic framework: `UnitAuras::update` = `SpellAuraHolder::Update` + `Aura::Update` (durations, `m_isPeriodic`
from the periodic handlers incl. MOD_REGEN/POWER_REGEN 5 s start, timer reset rule, expired-channel catch-up ticks,
`m_periodicTick`, reset on refresh) for players and creatures; one dispatcher `world_periodic.rs`
(`OnPeriodicTick` -> effect by type -> `OnPeriodicTickEnd`; dummy ticks -> `OnPeriodicDummy`; PERIODIC_TRIGGER_SPELL
generic `Aura::TriggerSpell`: wearer/caster rule, owner casts on itself, channel aura on its target cast by the
channeler, rocket boots roll; Anger Management rage tick). Live: Renew 4 ticks, SW:P on a mob every 3 s. Not yet:
leech/mana leech/power burn/percent damage/funnels on either side, damage on players, the 68 custom trigger cases
(boss spells), channel object targets, mana-per-second channel drain (`m_timeCla`). S8f periodic scripts part 1 (L1 10000/10000, 8 of 8 mutations
caught; new harness hook kinds `init` and `periodic`, `sib=` aura of the hook's own holder): `OnAuraInit` runs in
`add_holder` (`SetPeriodicTimer`, `SetPositive`: Alone Against the World timer, Arcane Meditation 1 s, Improved
Devotion Aura 1 s, Calming River 5 s, Amplify/Dampen Magic positive flag); Arcane Meditation apply + dummy
(regen-while-casting triples below the mana threshold; new intent `ModifyAuraAmount`, no reapply), Improved
Devotion Aura dummy (45073 follows Devotion Aura), Calming River dummy. C++ finding: Calming River's auras are
type 107, C++ only calls `OnPeriodicDummy` for DUMMY auras, so its hook never runs (same in Rust). Arcane Power (part 2, L1
10000/10000, 4 of 4 mutations caught, new hook kind `pamount`): player PERIODIC_MANA_LEECH tick (misc power, power
type check, caster alive, `OnPeriodicCalculateAmount`, `dither`, drain capped at current power, gain times
`EffectMultipleValue` + SPELLMOD_MULTIPLE_VALUE for a self-caster, log with the multiplier), Arcane Power's drain
= 1 % max mana per s and its `OnPeriodicTickEnd` kill below 10 % mana (new intent `Kill`, players only). Not yet:
Alone Against the World dummy (needs pet + applied-state), leech threat, AURA_INTERRUPT_FLAG_DAMAGE removal on
leech ticks, creature power, SPELLMOD_ACTIVATION_TIME on periods (`CalculatePeriodic`). Periodic damage hooks
(part 3, L1 10000/10000, 5 of 6 mutations caught; hook kinds `pdamage`, `afterdeal`, `chain=` rank key, harness
now clears its chain map per case): creature DoT tick runs `OnPeriodicCalculateAmount` (dithered), Starshards'
growth, `OnPeriodicDamageCalculateAmount` (dithered), then the damage taken/resist/log as before, and
`OnPeriodicDamageAfterDeal`; ported Drain Soul's Soul Siphon (+2/4/6 % per caster affliction, max 4; holders seen as
(spell, caster) pairs) and Curse of Doom's Doomguard on a killing tick (1 in 10). `TickHook` = owned hook snapshot.
Survivor: Curse of Doom's alive check (behind the 1-in-10 roll). Not yet: Volley, Consecration, Thundercall
(persistent areas), Hellfire (damage on players), Drain Life (leech), Preservation (heal bonus), Ignite threat
split, Gnomish Death Ray, Dark Harvest. `OnPeriodicTrigger` (part 4, L1 10000/10000, 4 of 4
mutations caught, hook kind `trigger`; new query `owner_stat`): runs in the world's `Aura::TriggerSpell` after the
channel retargeting and before the generic cast, also when the effect has no trigger spell; ported Frenzied
Regeneration (up to 10 rage -> 22845 heal of percent of Stamina per rage), Earthshatterer T3 (28820 drops without a
Lightning Shield), Mana Tide. C++ finding: Mana Tide's aura is PERIODIC_ENERGIZE, so its trigger hook never runs
(same in Rust). Not yet: Icicles (channel targets), Frost Trap (traps), Darkmoon vehicle. Spell Momentum passive
(51003; L1 3 of 3 mutations caught; new query `owner_moving` = MOVEFLAG_MASK_MOVING of players, creatures false):
1 s dummy timer, 51002 cast while moving, removed while standing. PW:S Resurgence (apply hook; L1, 5 of 5
mutations caught): `Aura.initial_absorb` (`m_initialAbsorbAmount`, snapshot of SCHOOL_ABSORB/MANA_SHIELD at
construction), a shield-break removal with Resurgent Shield (45560) on the priest casts 51477 with holy power =
talent % of the starting absorb (bp0 and bp1) and a mana refund of % of the shield's cost (bp2); new query
`spell_simple_value`. Harness: custom casts now also print bp1:bp2 when either is set (was: bp0 only, so
second/third base points were never compared). `TWRS_TRACE_PROCS=1` also traces aura scripts. Test protocol updated
(sections E, F; build steps).
L1 now 10000/10000
(generator steers hard-to-reach success paths) incl. multi-proc sequences (steps=, per-owner memory). New intents:
`ModifyPower`, `StackAura` (Ignite grows the victim's aura: `UnitAuras::restack`), `OwnerState` (C++ static
per-owner maps -> `World::proc_script_state`); `Cast::serial` (C++ compares `Spell*`), creature
`mechanic_immune_mask` loaded. Not ported: Enlighten, Lightwell, Ignite's threat split by contributor (no threat
tables). World gaps: second-target search players-only over visible creatures, no LoS; `Spell::m_absorbed` not
tracked (Ignite adds 0).
Live check of F6-F10 (2026-12-11, probe on 8192, borrowed 60s on RSTEST2: Silverseeker 79, Thor 18, Vanor 144,
Bubbstastic 11 + spell 27850; bot accounts were 11, 5, 18, 5) found three world gaps L1 cannot see, all fixed: (1) script
lookup keyed by struct name, C++ registers `spell_priest_power_word_shield` for the aura struct `..._aura`, so
Resurgence never fired live; `script_kat.sh` now refuses factory keys that are not registered names. (2) the world
dropped custom base points 1-2 and ignored them on self casts (heal, energize, aura): `ProcAction::CastCustom.bp` is
`[Option<i32>; 3]` (None = C++ nullptr; proc handler passes non-zero only, scripts pass bp0 always), harnesses print
`-` for null; `PendingHit.bp`, `cast_self_custom`, `heal_player_bp`, `self_energize_bp`. (3) a self cast ran only one
of heal / energize / aura (Resurgence lost its auras). Results: F6 talent 20 <-> 60 at 35 %, cast regen 26 -> 44
per tick; F7 hook adds/removes 45073 (hidden passive, no icon in C++ either); F8 54 mana/s on 5.4k; F9 -10 rage, +81
per tick; F10 shield 1285 breaks, Resurgence [127, 127, 125]. Periodic and trigger hooks traced with
`TWRS_TRACE_PROCS`. Start/stop/restart scripts `~/tortoise-wow/{start,stop,restart}_rs_server.sh` (tmux
`tortoise-rs`; outside rs/). CMSG_CHAR_CREATE unhandled (M6).
User report 2026-12-11 (PW:F stamina, loot, Mind Flay bar, Shadowform, fear): player stats were only computed at
login (`update_all_stats`); live aura changes moved the modifiers but never the fields (C++ `HandleStatModifier`
recomputes once `CanModifyStats`). `sync_auras` now recomputes after each event batch: PW:F 10938 + Improved PW:F 2
gives +70 live (75 -> 145). Same gap open for equipment swaps (bonuses only at login). Open from the report: channels
(no `MSG_CHANNEL_START/UPDATE`, no channel state: interrupts, cancel), creature crowd control movement (fear flee,
root ignored; only stun stops the AI), loot (probe loots melee and spell kills fine; a quest-starter item slot got
no answer), Shadowform + holy spells (C++ refuses with NOT_SHAPESHIFT, as Rust does).
Channels (`world_channel.rs`): SendChannelStart (duration + SPELLMOD_DURATION, MSG_CHANNEL_START, channel object
and spell fields), `Spell::update` checks (movement with the three interrupt-flag kinds, jump, turning, cannot-react,
death, HasValidUnitPresentInTargetList), normal end with the 1 s ChannelResetEvent, `Spell::cancel` (auras off living
targets, MSG_CHANNEL_UPDATE 0, interrupt), CMSG_CANCEL_CHANNELLING, a new cast interrupts (SetCurrentCastedSpell).
Probe: Mind Flay 18807 3 s bar, 3 ticks, reset 1 s later; cancel stops ticks. Not yet: DelayedChannel pushback (also
no cast pushback), persistent area channels, the self-root move exception. Loot requests are logged (real client
"window does not open" not reproduced by the probe). Creature fear and root (`world_flee.rs`): `FearMovementGenerator<Creature>` (2 s initial run away from the caster,
then 20 yd random runs, 45 yd path limit, 200-500 ms pauses), `GetWalkRandomPosition` (new Detour binding
findRandomPointAroundCircle, the server RNG passed through), `ModConfuseSpell` begin and end (UNIT_FLAG_FLEEING,
target cleared, chase restored). Root stops the chase but not the swing. Area spells now take every non-friendly
attackable creature (`SPELL_TARGETS_AOE_DAMAGE`), not only hostile ones: Psychic Scream on a neutral mob hit nothing
before. Probe: Psychic Scream 10890, flag on, 4 flee runs, flag off after 8 s, chase again. Not yet: confuse
movement, low-health fleeing, CallForHelp while fleeing, players feared (needs creature casts), player reputation in
the friendly check. Equipment swaps: item moves are not ported at all (M6), so no M5 stat gap there.
Cast pushback (`pushback_on_damage` in `world_channel.rs`, from creature melee hits): `Spell::Delayed` (abort-on-damage
interrupt, 1000/800/600/400/200 ms, capped at the cast time, SMSG_SPELL_DELAYED), `DelayedChannel` (timer and the
target auras' duration with skipped time, so fewer ticks, MSG_CHANNEL_UPDATE), channel break on damage flags, the
resist roll (SPELLMOD_NOT_LOSE_CASTING_TIME, SPELL_AURA_RESIST_PUSHBACK). Probe: Greater Heal 2 delays (+1.8 s),
Mind Flay 3000 -> 1600 ms and 2 ticks. Only creature melee deals damage to players yet, so that is the only caller.
AuraScript value hooks (`OnAuraValueCalculate`, 9 scripts: Gnomish Death Ray tick, Exploit Vulnerability, Rupture,
Cloaked in Shadows, Rapid Deterioration, Unleashed Potential, Tree of Life, Vengeance, Stoneskin): L1 2000 new cases
(script_kat `value` hook, own RNG so the 10000 older cases stay byte-equal), 10 of 10 mutations caught. World:
`UnitAuras::self_values` (AP, combo, max health, spirit, cast speed, fire/shadow spell power, creature type mask,
combo target), refreshed before a player's casts, proc casts and spell hits; `value_caster` snapshots a caster for
`add_from_caster`; hooks run in `cast_self_custom` / `add_from_caster` (added by spell) / `add_aura` and on stack
growth (SetStackAmount). Gaps: loaded auras skip the hook (C++ runs it with no caster), Death Ray's urand roll not
drawn in the world (keeps the base value), player creature type is always humanoid (forms ignored).
Found live: rogues had no combo points at all (`EffectAddComboPoints` missing) and `CalculateSpellDamage` ignored
`EffectPointsPerComboPoint`, so no finisher scaled. Both ported (`effect_value_roll_on` with the combo target).
Probe (Garric, rogue 60, borrowed): 3 Sinister Strikes, Rupture ticks 100 = 60 + 3 x 8 + AP x 3 / 100.
`CalculateDuration` ported as `UnitAuras::calculate_duration` (combo points towards max duration, Rip script,
caster's SPELLMOD_DURATION, Planning Ahead 5066): auras a player puts on others now take the caster's duration
mods too (before: only own auras). Spells aimed at an enemy with `TARGET_UNIT_CASTER` aura effects apply those
on the caster (TWoW Slice and Dice was a silent no-op). Probe: Slice and Dice with 3 points 21750 ms =
(6000 + 15000 x 3/5) x 1.45 (Improved Blade Tactics 3).
AuraScript `OnAbsorb` (Earthen Bulwark, the only C++ user): L1 1000 new cases (13000 total), 5 of 5 mutations
caught; wired into `UnitAuras::absorb_damage` (share of the hit, charge kept). Not checked live yet (C29).
Creature DoTs on players: `player_periodic_damage` (PERIODIC_DAMAGE and _PERCENT: script amount hooks, damage
taken, resist at a tenth, absorb shields, log, death with evade). Creature proc casts of pure aura spells now land
on the victim (`proc_cast` creature -> player), amounts rolled at the creature's level (`apply_creature_aura_bp`;
Dazed went through the target's level before, same value). Gaps: no hit roll for those procs, weapon-class DoTs
use the white-swing damage taken, no procs from the tick. Probe: Living Decay's Withered Touch on Garric,
93 shadow every 10 s.
Creature assistance (`world_assist.rs`): `CallAssistance` once per fight at AttackStart (same faction template,
`CanAssistTo`, 10 yd + bounding radii, LOS, `CreatureFamilyAssistanceRadius/Delay`), the delayed event runs the
assistants last-found first without their own call; `CallForHelp(call_for_help_range)` each second while a
fighter is more than 10 yd from its spawn (friendly factions, assistants call further). Search covers the
victim's visible creatures. Gaps: linked leash timers, creature victims. Probe: Garric pulls a Skeletal
Executioner, two neighbours join (36 creature swings in 30 s).
Low-health flee is script-only in vMaNGOS (SCRIPT_COMMAND_FLEE / EventAI), not core: waits for EventAI.
S9 creature spell lists (`world_creature_cast.rs`, 35,639 spawns have one): `creature_spells` loaded as C++
(seconds x 1000, probability 0/over 100 -> 100, min > max skipped, unknown spells dropped), `UpdateSpellsList`
every 1200 ms in combat, `DoSpellsListCasts` (cooldowns, one cast per pass unless triggered, repeat delays,
CF_MAIN_RANGED_SPELL stands and stops melee), `TryToCast` flags (aura not present, target casting, melee
only / not in melee, target unreachable, immune), CheckCast subset (stun, silence, pacify, range with combat
reach, LOS, mana), chance roll, cast bars (SPELL_START, chase held for movement-interrupt spells, no swings
while casting, stun/fear interrupt with SPELL_FAILED_OTHER), SPELL_GO with the hit roll (mobs never crit),
effects: auras on the player at the creature's level, school and weapon damage (done/taken, resist, absorb,
log, death, pushback), own auras through the creature's aura engine, self heals. Targets: self (0, 6) and the
victim (1, 4); others, list scripts and other effects are logged once per spell ("creature spell N: ...").
Gaps: friendly target searches (heals on allies), missiles (applied at once), area spells, player interrupts
(Kick, Counterspell), school lockouts, creature spell cooldown categories, C++ draw order of the targets.
Probe: Dark Caster (EPL) chains Shadow Bolt (3 s bar, 374-456 shadow, one resist) and Shadow Word: Pain
(98/tick); Vile Tutor casts Shadow Shield once.
Player interrupts (`EffectInterruptCast` on creatures): silenceable casts with SPELL_INTERRUPT_FLAG_DAMAGE stop
and their school is locked for the interrupting spell's duration (`ProhibitSpellSchool`; the spell list
refuses locked schools). Interrupt-only spells (Counterspell) now reach their target (hit roll included).
Probe `PROBE_REACT=1769`: Kick 150 ms into a Shadow Bolt interrupts it; next Shadow Bolt 6.3 s later.
Friendly spell list targets 15-18 (`FindLowestHpFriendlyUnit` over the victim's hostile list, newest attacker
first, `Fight::hate_seq`; `FindFriendlyUnitMissingBuff` over the caster and the creatures the victim sees,
not in C++ grid order, players skipped); heals and auras on other creatures. Probe: Timbermaw Shaman heals
its ally at 49% (Healing Wave 752). `Creature::RegenerateAll` every 2 s (`regeneration` flags): out of combat
max/3 health and mana, in combat mana `GetRegenMPPerSpirit` at spirit 0 x Rate.Mana (paladin 7, mage 6,
others 0) outside the five-second rule. Probe: Storm Bay Oracle goes dry after 6 Lightning Bolts (cost 320 at
level 54) and regains 7 per 2 s.
Creature guids carry the chosen entry (`ObjectGuid(HIGHGUID_UNIT, cinfo->entry, low)`), as do the per-guid
scale lookups; `Creatures::index_of` is a low-guid hash lookup instead of a scan over all built creatures.
NEXT AuraScript value + absorb hooks. Plan for `OnAuraValueCalculate` (Aura ctor: value = points x stack, then the
hook; 10 scripts: Vengeance, Exploit Vulnerability, Rupture, Cloaked in Shadows, Tree of Life, Stoneskin, Rapid
Deterioration, Unleashed Potential, Death Ray): two-phase in the world, (1) `UnitAuras::preview_amounts` (immutable,
same stack/points/override as `add_from_caster`), (2) `scripts::on_aura_value_calculate` with a `WorldView` owner =
caster, other = target, (3) `add_from_caster` with the hooked amounts; self-cast/passive paths (`cast_self`,
`add_aura`) take an optional precomputed override from their world callers. OnAbsorb: Earthen Bulwark in the absorb
loop (`aura.rs` ~1130). Shadow of Death, Enlighten, remaining periodic scripts that need pets/totems/traps/channels (listed above), creature casts (S9; with them dispel immunity, Stoneform) and EventAI (step 6),
Intercept/Hamstring (creature speed), item moves/equip (M6). Test instance: `oracle/run/mangosd-rs-m5` (port 8192,
`pid` file); the user's instance is `oracle/run/mangosd-rs` (port 8191, the user restarts it). Probe:
`PROBE_CHAR=Lixxi PROBE_CAST="2457,w1,6178@target" PROBE_CAST_DIST=20 ./target/release/world-probe 127.0.0.1:3725
127.0.0.1:8192 rstest rstest`; fights: `PROBE_FIGHT=1 PROBE_FIGHT_CAST=<spell>`; `-<spell>` cancels an aura,
`w<s>` waits. Test characters change the twrs_char copy, so aura-check/fields-check differ for guids 7 and 10
(not code regressions; reset with `tools/oracle/reset_test_char.sh`).

## Git

This repo is the tracking repo: commit per finished step, push at gates. Remote: andreaslebherz/tortoise-rs on GitHub (private), pushed at gates. C++ oracle changes: `tools/oracle/export-patches.sh` -> `oracle/patches/`.

## How to run things

```
export PATH=$HOME/.cargo/bin:$PATH          # Rust toolchain (not on PATH by default)
cargo test --release                         # all Rust tests (48 at last count)
python3 -I tools/oracle/oracle.py run NAME --bots N --ticks T --seed S [--detail]
./target/release/digest-diff A/trace.txt B/trace.txt
cmake --build ~/tortoise-wow/oracle/build --target mangosd -j6   # oracle rebuild (full: ~22 min)
```

DB: user `tortoise_rs`, creds `~/.config/tortoise-rs/my.cnf`; copies `twrs_*`; snapshot `oracle/run/snapshots/base`
(each oracle run restores it and recreates test account RSTEST/rstest).
