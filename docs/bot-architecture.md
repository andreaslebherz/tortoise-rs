# Bot architecture (decision record)

Status: accepted 2026-12-09. Study page: https://claude.ai/artifact/B84f3Jq3JHK2z4PuBhHmPU
(source `~/tortoise-wow/reports/2026-12-09-bot-architecture-study/`).

Goal (user, 2026-12-09): as many bots as the hardware allows for a lively world: levelling, auction house
economy, battlegrounds, dungeons. No fixed number (5,000 was dropped as a target).

## Decisions

1. **Character vs presence.** Every bot is a character in an in-memory registry (level, gold, inventory,
   quest log, reputation, persona, current activity). Its presence is `Active(EntityId)`, `Passive(GraphPos)`
   or `Offline`. Who, friends, guild, mail, AH, channels, LFG and invites key on the character id, never on
   the map entity. Designed into M6; only Active and Offline exist until M11.
2. **Population tiers (M11).** Passive bots live on a baked zone graph (hubs, quest areas, grind spots,
   routes; travel times from Detour, offline). They wake no cells, use no Detour and send no packets.
   Promotion near the player (radius plus margin, demote with a larger radius and a delay, look-ahead on
   taxis, hearth and summons, a per-tick budget) continues the stored activity at the graph position.
   Dungeons and battlegrounds without the player are resolved by a model calibrated from active-bot logs.
   One AH and one item model for both tiers, with gold and item sinks. Online schedules and a density cap
   for cities.
3. **No async runtime in the simulation.** The tick stays the phase pipeline of `kernel-design.md` on a
   work-stealing pool. Continents, instances and battlegrounds are jobs inside the same tick. Threads with
   channels only at the edges (network, DB writer, LLM bridge); every inbound message is tick-stamped and
   ordered in phase 1 and recorded for replay. Tokio may be used inside the LLM bridge only.
4. **Behaviour trees plus utility choice (M8).** Own flat runner: a BT.CPP v4 XML subset compiled to a node
   array, trees shared per class/role, a few bytes of state per node per bot, tick = pure function of the
   think-phase view returning status and intents. Combat and healing choices go through a `UtilitySelect`
   node scored from a pre-think feature-table stage (health deficit, recent damage, time to death, threat,
   dispels, range, cached LOS). Typed blackboard; cast, cooldown and aura state is read from the unit, never
   copied. Humanlike layer: per-event reaction delays, softmax choice noise, commitment margin and mistake
   budgets from the persona, all drawn from the counter RNG so replays stay identical. Groot2 is the editor;
   no tree viewer is built for now.
5. **LLM sidecar (M9).** Bridge thread with priority classes (command, direct, social, ambient, batch),
   deadlines and stale-drop. A fixed parser handles common commands first; the model only fills a closed
   JSON schema that the server validates and writes into expiring directive slots. Memory lives in our
   database; the model node is stateless. Never in a combat decision path.

## Dropped

Tokio actors per map or for the economy, bounded channels inside the tick, the `behaviortree` crate as
runtime (async, per-bot boxed trees), GPU population agents at this scale (the stage interface stays).
